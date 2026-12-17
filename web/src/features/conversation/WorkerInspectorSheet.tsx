import { useEffect, useRef, useState } from 'react'

import { useSheetDismiss } from '../useSheetDismiss'
import type { WorkerNode } from './workers'
import { workerElapsedLabel, workerUsageLabel } from './workers'

function tierLabel(tier: string): string {
  if (tier === 'middle') return 'Middle'
  if (tier === 'worker') return 'Worker'
  return tier.charAt(0).toUpperCase() + tier.slice(1)
}

function statusLabel(worker: WorkerNode): string {
  if (worker.status === 'done') return 'Done'
  return worker.status.charAt(0).toUpperCase() + worker.status.slice(1)
}

function activityText(text: string | undefined): string {
  return text === undefined || text.trim() === '' ? 'No details recorded.' : text
}

export function WorkerInspectorSheet({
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
  const closeRef = useRef<HTMLButtonElement>(null)
  const sheetRef = useRef<HTMLElement>(null)
  useSheetDismiss(onClose, closeRef)
  useEffect(() => {
    const sheet = sheetRef.current
    if (sheet === null) return
    const keydown = (event: KeyboardEvent) => {
      if (event.key !== 'Tab') return
      const focusable = [...sheet.querySelectorAll<HTMLElement>('button, [href], input, select, textarea, [tabindex]:not([tabindex="-1"])')]
        .filter((element) => !element.hasAttribute('disabled') && element.getClientRects().length > 0)
      if (focusable.length === 0) {
        event.preventDefault()
        return
      }
      const first = focusable[0]
      const last = focusable[focusable.length - 1]
      const active = document.activeElement
      if (event.shiftKey && (active === first || active === null || !sheet.contains(active))) {
        event.preventDefault()
        last.focus()
      } else if (!event.shiftKey && active === last) {
        event.preventDefault()
        first.focus()
      }
    }
    document.addEventListener('keydown', keydown)
    return () => document.removeEventListener('keydown', keydown)
  }, [])

  const [now, setNow] = useState(() => Date.now())
  useEffect(() => {
    if (worker.status !== 'running' && worker.status !== 'waiting') return
    const timer = window.setInterval(() => setNow(Date.now()), 1000)
    return () => window.clearInterval(timer)
  }, [worker.status])
  const parent = workers.find((candidate) => candidate.id === worker.parentId)
  const parentTitle = parent?.title ?? (rootId !== undefined && worker.parentId === rootId ? 'Lead' : undefined)
  const usage = workerUsageLabel(worker)
  const configuration = [worker.harness, worker.model, worker.effort].filter((part): part is string => part !== undefined && part !== '').join(' · ')
  return (
    <div className="worker-sheet-layer" role="presentation" onClick={(event) => {
      if (event.target === event.currentTarget) onClose()
    }}>
      <aside ref={sheetRef} className="worker-sheet" role="dialog" aria-modal="true" aria-label={`Worker inspector ${worker.title}`}>
        <header className="worker-sheet-header">
          <div>
            <span className="worker-tier-badge">{tierLabel(worker.tier)}</span>
            <h2>{worker.title}</h2>
            <p className="worker-sheet-meta">
              {statusLabel(worker)}
              {worker.stopReason !== undefined ? ` · ${worker.stopReason}` : ''}
              {' · '}
              <span className="worker-elapsed">{workerElapsedLabel(worker, now)}</span>
            </p>
          </div>
          <button ref={closeRef} type="button" className="quiet-button" aria-label="Close worker inspector" onClick={onClose}>
            Close
          </button>
        </header>
        {worker.parentId !== '' && (
          <button
            type="button"
            className="quiet-button worker-parent-link"
            onClick={() => parent !== undefined ? onOpenWorker(parent.id) : onClose()}
          >
            ← Back to parent{parentTitle !== undefined ? ` · ${parentTitle}` : ''}
          </button>
        )}
        <dl className="worker-facts">
          {configuration !== '' && (
            <>
              <dt>Configuration</dt>
              <dd>{configuration}</dd>
            </>
          )}
          {worker.cwd !== undefined && (
            <>
              <dt>Working directory</dt>
              <dd><code>{worker.cwd}</code></dd>
            </>
          )}
          {usage !== '' && (
            <>
              <dt>Usage</dt>
              <dd>{usage}</dd>
            </>
          )}
        </dl>
        <section className="worker-sheet-section" aria-label="Task">
          <h3>Task</h3>
          <p className="worker-copy">{worker.task !== '' ? worker.task : 'No dispatched task recorded.'}</p>
        </section>
        <section className="worker-sheet-section" aria-label="Timeline">
          <h3>Timeline</h3>
          {worker.messages.length === 0 ? (
            <p className="muted-block">No worker messages recorded.</p>
          ) : (
            <ol className="worker-timeline">
              {worker.messages.map((message, index) => (
                <li key={`${message.direction}-${index}`}>
                  <span className="worker-message-direction">{message.direction === 'dispatch' ? '→ Dispatched' : '← Reported'}</span>
                  <p className="worker-copy">{message.text}</p>
                </li>
              ))}
            </ol>
          )}
        </section>
        <section className="worker-sheet-section" aria-label="Live activity">
          <h3>Live activity</h3>
          {worker.activities.length === 0 ? (
            <p className="muted-block">No streamed worker activity recorded.</p>
          ) : (
            <ol className="worker-activity-list">
              {worker.activities.map((activity) => (
                <li key={activity.id}>
                  <div className="worker-activity-head">
                    <strong>{activity.title}</strong>
                    {activity.status !== undefined && <span className="activity-status">{activity.status}</span>}
                  </div>
                  {activity.text !== undefined && activity.text.trim() !== '' && (
                    <pre className="worker-activity-text">{activityText(activity.text)}</pre>
                  )}
                </li>
              ))}
            </ol>
          )}
        </section>
        <section className="worker-sheet-section" aria-label="Report">
          <h3>Report</h3>
          <p className="worker-copy">{worker.report !== '' ? worker.report : 'No report yet.'}</p>
        </section>
      </aside>
    </div>
  )
}
