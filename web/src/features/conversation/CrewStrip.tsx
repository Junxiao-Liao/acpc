import { memo, useEffect, useState } from 'react'

import { formatActor } from '../../hosted/projection/activityProjection'
import { STRINGS } from '../../strings'
import type { WorkerTreeRow } from './workers'
import {
  latestWorkerActivity,
  workerActive,
  workerAttention,
  workerElapsedLabel,
  workerUsageLabel,
} from './workers'

function glyph(status: string): string {
  if (status === 'running') return '●'
  if (status === 'waiting' || status === 'queued') return '◌'
  if (status === 'done') return '✓'
  if (status === 'failed') return '×'
  return '⊘'
}

function statusLabel(status: string): string {
  return status.charAt(0).toUpperCase() + status.slice(1)
}

function tierLabel(tier: string): string {
  return STRINGS.chat.crew.tierLabel(tier)
}

export const CrewStrip = memo(function CrewStrip({
  rows,
  onOpenWorker,
}: {
  rows: readonly WorkerTreeRow[]
  onOpenWorker: (workerId: string) => void
}) {
  const visible =
    rows.length > 0 && rows.some((row) => workerActive(row.worker) || workerAttention(row.worker))
  const [now, setNow] = useState(() => Date.now())
  useEffect(() => {
    if (!visible) return
    const timer = window.setInterval(() => setNow(Date.now()), 1000)
    return () => window.clearInterval(timer)
  }, [visible])
  if (!visible) return null
  const attentionCount = rows.filter((row) => workerAttention(row.worker)).length
  const activeCount = rows.filter((row) => workerActive(row.worker)).length
  return (
    <section className="crew-strip" aria-label={STRINGS.chat.crew.label}>
      <div className="crew-strip-head">
        <strong>{STRINGS.chat.crew.title}</strong>
        <span className="muted-inline">
          {STRINGS.chat.crew.activeSummary(activeCount, attentionCount)}
        </span>
      </div>
      <ol className="crew-strip-list">
        {rows.map((row) => {
          const worker = row.worker
          const activity = latestWorkerActivity(worker)
          const usage = workerUsageLabel(worker)
          const actor = formatActor(worker.harness, worker.model)
          return (
            <li key={row.id}>
              <button
                type="button"
                className="crew-row"
                data-status={worker.status}
                data-attention={workerAttention(worker) || undefined}
                onClick={() => onOpenWorker(worker.id)}
              >
                <span
                  className="crew-tree-indent"
                  style={{ paddingInlineStart: `${row.depth * 1.1}rem` }}
                >
                  {row.depth > 0 && (
                    <span className="crew-tree-branch">{STRINGS.common.workers.treeBranch}</span>
                  )}
                  <span
                    className="worker-anchor-glyph"
                    data-tone={
                      worker.status === 'cancelled' || worker.approvalIds.length > 0
                        ? 'cancelled'
                        : workerAttention(worker)
                          ? 'failed'
                          : workerActive(worker)
                            ? 'active'
                            : 'neutral'
                    }
                  >
                    {glyph(worker.status)}
                  </span>
                </span>
                <span className="worker-tier-badge">{tierLabel(worker.tier)}</span>
                <span className="crew-worker-name">{worker.title}</span>
                {actor !== undefined && <span className="activity-actor">{actor}</span>}
                <span className="crew-worker-status">{statusLabel(worker.status)}</span>
                {activity !== '' && <span className="crew-worker-activity">{activity}</span>}
                <span className="worker-elapsed">{workerElapsedLabel(worker, now)}</span>
                {usage !== '' && <span className="crew-worker-usage">{usage}</span>}
              </button>
            </li>
          )
        })}
      </ol>
    </section>
  )
})
