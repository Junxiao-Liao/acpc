import { memo, useEffect, useState } from 'react'
import { STRINGS } from '../../strings'
import { WorkerRowText } from './WorkerRowText'
import type { WorkerTreeRow } from './workers'
import {
  workerActive,
  workerAttention,
  workerDetails,
  workerElapsedLabel,
  workerMark,
  workerStatusLabel,
  workerUsageLabel,
} from './workers'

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
          const mark = workerMark(worker)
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
                  <span className="worker-anchor-glyph" data-tone={mark.tone}>
                    {mark.glyph}
                  </span>
                </span>
                <WorkerRowText
                  name={worker.title}
                  status={workerStatusLabel(worker)}
                  tone={mark.tone}
                  elapsed={workerElapsedLabel(worker, now)}
                  details={workerDetails(worker)}
                  usage={workerUsageLabel(worker)}
                />
              </button>
            </li>
          )
        })}
      </ol>
    </section>
  )
})
