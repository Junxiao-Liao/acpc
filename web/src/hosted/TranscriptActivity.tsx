import { useEffect, useState } from 'react'

import { formatActor } from './activityProjection'
import type { Activity } from './activityProjection'
import type { WorkerNode } from '../features/conversation/workers'
import { latestWorkerActivity, workerElapsedLabel } from '../features/conversation/workers'

function glyph(status: string): string {
  const normalized = status.toLowerCase()
  if (normalized === 'running') return '●'
  if (normalized === 'waiting' || normalized === 'pending') return '◌'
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

export function TranscriptActivity({
  activity,
  worker,
  onOpenWorker,
}: {
  activity: Activity
  worker?: WorkerNode
  onOpenWorker?: (workerId: string) => void
}) {
  const active = worker !== undefined && (worker.status === 'running' || worker.status === 'waiting')
  const now = useActiveClock(active)
  if (activity.kind === 'worker') {
    const title = worker?.title ?? activity.title ?? 'Worker'
    const tier = worker?.tier ?? 'worker'
    const detail = worker !== undefined ? latestWorkerActivity(worker) : activity.name
    const status = worker?.status === 'done' ? 'Done' : worker?.status === 'failed' ? 'Failed' : worker?.status === 'cancelled' ? 'Cancelled' : worker?.status === 'waiting' ? 'Waiting' : worker?.status === 'running' ? 'Running' : activity.status
    const actor = formatActor(worker?.harness, worker?.model)
    const content = (
      <>
        <span className="worker-anchor-glyph" data-tone={worker?.status === 'cancelled' || (worker?.approvalIds.length ?? 0) > 0 ? 'cancelled' : activity.tone}>{glyph(status)}</span>
        <span className="worker-tier-badge">{tier === 'middle' ? 'Middle' : 'Worker'}</span>
        <span className="activity-title">{title}</span>
        {actor !== undefined && <span className="activity-actor">{actor}</span>}
        {detail !== undefined && detail !== '' && <span className="worker-anchor-detail">{detail}</span>}
        {worker !== undefined && <span className="worker-elapsed">{workerElapsedLabel(worker, now)}</span>}
        <span className="activity-status" data-tone={activity.tone}>{status}</span>
      </>
    )
    return (
      <li className="transcript-activity worker-anchor">
        {onOpenWorker !== undefined && activity.workerId !== undefined && worker !== undefined ? (
          <button type="button" className="worker-anchor-button" onClick={() => onOpenWorker(activity.workerId ?? '')}>
            {content}
          </button>
        ) : content}
      </li>
    )
  }
  const category = 'Tool'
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
