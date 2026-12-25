import { useEffect, useState } from 'react'
import { WorkerRowText } from '../../features/conversation/transcript/WorkerRowText'
import type { WorkerNode } from '../../features/conversation/workers'
import {
  workerActive,
  workerDetails,
  workerElapsedLabel,
  workerMark,
  workerStatusLabel,
} from '../../features/conversation/workers'
import { STRINGS } from '../../strings'
import type { Activity } from '../projection/activityProjection'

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
  const mark =
    worker === undefined
      ? { glyph: glyph(activity.status), tone: activity.tone }
      : workerMark(worker)
  const content = (
    <>
      <span className="worker-anchor-glyph" data-tone={mark.tone}>
        {mark.glyph}
      </span>
      <WorkerRowText
        name={worker?.title ?? activity.title ?? STRINGS.chat.usage.workerFallback}
        tier={STRINGS.chat.usage.tierLabel(worker?.tier ?? 'worker')}
        status={worker === undefined ? activity.status : workerStatusLabel(worker)}
        tone={mark.tone}
        elapsed={worker === undefined ? '' : workerElapsedLabel(worker, now)}
        details={worker === undefined ? (activity.name ?? '') : workerDetails(worker)}
      />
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
