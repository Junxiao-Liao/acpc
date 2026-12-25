import { useEffect, useState } from 'react'
import type { WorkerNode } from '../../features/conversation/workers'
import {
  latestWorkerActivity,
  workerActive,
  workerElapsedLabel,
} from '../../features/conversation/workers'
import { STRINGS } from '../../strings'
import type { Activity } from '../projection/activityProjection'
import { formatActor } from '../projection/activityProjection'

function glyph(status: string): string {
  const normalized = status.toLowerCase()
  if (normalized === 'running') return '●'
  if (['waiting', 'pending', 'queued'].includes(normalized)) return '◌'
  if (normalized === 'done' || normalized === 'completed') return '✓'
  if (normalized === 'cancelled') return '⊘'
  if (normalized === 'failed' || normalized === 'refused') return '×'
  return '·'
}

function useActiveClock(active: boolean): number {
  const [now, setNow] = useState(() => Date.now())
  useEffect(() => {
    if (!active) return
    const timer = window.setInterval(() => setNow(Date.now()), 1000)
    return () => window.clearInterval(timer)
  }, [active])
  return now
}

function workerStatusLabel(worker: WorkerNode | undefined, fallback: string): string {
  switch (worker?.status) {
    case 'done':
      return STRINGS.common.status.done
    case 'failed':
      return STRINGS.common.status.failed
    case 'cancelled':
      return STRINGS.common.status.cancelled
    case 'queued':
      return STRINGS.common.status.queued
    case 'waiting':
      return STRINGS.common.status.waiting
    case 'running':
      return STRINGS.common.status.running
    default:
      return fallback
  }
}

function WorkerAnchorRow({
  activity,
  worker,
  now,
  onOpenWorker,
}: {
  activity: Activity
  worker?: WorkerNode
  now: number
  onOpenWorker?: (workerId: string) => void
}) {
  const title = worker?.title ?? activity.title ?? STRINGS.chat.usage.workerFallback
  const tier = worker?.tier ?? 'worker'
  const detail = worker !== undefined ? latestWorkerActivity(worker) : activity.name
  const status = workerStatusLabel(worker, activity.status)
  const actor = formatActor(worker?.harness, worker?.model)
  const glyphTone =
    worker?.status === 'cancelled' || (worker?.approvalIds.length ?? 0) > 0
      ? 'cancelled'
      : activity.tone
  const content = (
    <>
      <span className="worker-anchor-glyph" data-tone={glyphTone}>
        {glyph(status)}
      </span>
      <span className="worker-tier-badge">
        {tier === 'middle' ? STRINGS.common.roles.middle : STRINGS.common.roles.worker}
      </span>
      <span className="activity-title">{title}</span>
      {actor !== undefined && <span className="activity-actor">{actor}</span>}
      {detail !== undefined && detail !== '' && (
        <span className="worker-anchor-detail">{detail}</span>
      )}
      {worker !== undefined && (
        <span className="worker-elapsed">{workerElapsedLabel(worker, now)}</span>
      )}
      <span className="activity-status" data-tone={activity.tone}>
        {status}
      </span>
    </>
  )
  const workerId = activity.workerId
  return (
    <li className="transcript-activity worker-anchor">
      {onOpenWorker !== undefined && workerId !== undefined && worker !== undefined ? (
        <button
          type="button"
          className="worker-anchor-button"
          onClick={() => onOpenWorker(workerId)}
        >
          {content}
        </button>
      ) : (
        content
      )}
    </li>
  )
}

export function TranscriptActivity({
  activity,
  worker,
  onOpenWorker,
}: {
  activity: Activity
  worker?: WorkerNode
  onOpenWorker?: (workerId: string) => void
}) {
  const active = worker !== undefined && workerActive(worker)
  const now = useActiveClock(active)
  if (activity.kind === 'worker') {
    return (
      <WorkerAnchorRow activity={activity} worker={worker} now={now} onOpenWorker={onOpenWorker} />
    )
  }
  const category = STRINGS.chat.usage.tool
  return (
    <li className="transcript-activity">
      <span className="activity-category">{category}</span>
      <span className="activity-title">{activity.title ?? activity.name ?? category}</span>
      {activity.actor !== undefined && <span className="activity-actor">{activity.actor}</span>}
      <span className="activity-status" data-tone={activity.tone}>
        {activity.status}
      </span>
    </li>
  )
}
