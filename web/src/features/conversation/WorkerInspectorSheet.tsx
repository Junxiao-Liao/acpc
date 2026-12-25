import { useEffect, useRef, useState } from 'react'
import { joinParts, STRINGS } from '../../strings'
import { useSheetDismiss } from '../useSheetDismiss'
import type { WorkerNode } from './workers'
import {
  workerActive,
  workerElapsedLabel,
  workerMark,
  workerStatusLabel,
  workerUsageLabel,
} from './workers'

function keyWorkerMessages(messages: WorkerNode['messages']) {
  const counts = new Map<string, number>()
  return messages.map((message) => {
    const base = `${message.direction}:${message.text.slice(0, 64)}`
    const count = (counts.get(base) ?? 0) + 1
    counts.set(base, count)
    return { key: `${base}:${count}`, message }
  })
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
  const layerRef = useRef<HTMLDivElement>(null)
  const sheetRef = useRef<HTMLElement>(null)
  const onCloseRef = useRef(onClose)
  onCloseRef.current = onClose
  useSheetDismiss(onClose, closeRef)
  useEffect(() => {
    const layer = layerRef.current
    if (layer === null) return
    const handleClick = (event: MouseEvent) => {
      if (event.target === layer) onCloseRef.current()
    }
    layer.addEventListener('click', handleClick)
    return () => layer.removeEventListener('click', handleClick)
  }, [])
  useEffect(() => {
    const sheet = sheetRef.current
    if (sheet === null) return
    const keydown = (event: KeyboardEvent) => {
      if (event.key !== 'Tab') return
      const focusable = [
        ...sheet.querySelectorAll<HTMLElement>(
          'button, [href], input, select, textarea, [tabindex]:not([tabindex="-1"])',
        ),
      ].filter(
        (element) => !element.hasAttribute('disabled') && element.getClientRects().length > 0,
      )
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
  const active = workerActive(worker)
  useEffect(() => {
    if (!active) return
    const timer = window.setInterval(() => setNow(Date.now()), 1000)
    return () => window.clearInterval(timer)
  }, [active])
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
  const configuration = joinParts([
    worker.harness,
    worker.model,
    worker.effort,
    workerUsageLabel(worker),
  ])
  return (
    <div ref={layerRef} className="worker-sheet-layer">
      <aside
        ref={sheetRef}
        className="worker-sheet"
        role="dialog"
        aria-modal="true"
        aria-label={STRINGS.chat.workerInspector.ariaLabel(worker.title)}
      >
        <header className="worker-sheet-header">
          <div>
            <span className="worker-tier-badge">{STRINGS.chat.usage.tierLabel(worker.tier)}</span>
            <h2>{worker.title}</h2>
            <p className="worker-sheet-meta">
              <span className="activity-status" data-tone={workerMark(worker).tone}>
                {state}
              </span>
              {elapsed !== '' && (
                <>
                  {STRINGS.common.separators.middleDot}
                  <span className="worker-elapsed">{elapsed}</span>
                </>
              )}
            </p>
          </div>
          <button
            ref={closeRef}
            type="button"
            className="quiet-button"
            aria-label={STRINGS.chat.workerInspector.closeAriaLabel}
            onClick={onClose}
          >
            {STRINGS.common.actions.close}
          </button>
        </header>
        {worker.parentId !== '' && (
          <button
            type="button"
            className="quiet-button worker-parent-link"
            onClick={() => (parent !== undefined ? onOpenWorker(parent.id) : onClose())}
          >
            {STRINGS.chat.workerInspector.backToParent(parentTitle)}
          </button>
        )}
        {configuration !== '' && <p className="worker-fact">{configuration}</p>}
        {worker.cwd !== undefined && (
          <p className="worker-fact">
            <code>{worker.cwd}</code>
          </p>
        )}
        {keyWorkerMessages(worker.messages).map(({ key, message }) => {
          const heading =
            message.direction === 'dispatch'
              ? STRINGS.chat.workerInspector.task
              : STRINGS.chat.workerInspector.report
          return (
            <section key={key} className="worker-sheet-section" aria-label={heading}>
              <h3>{heading}</h3>
              <p className="worker-copy">{message.text}</p>
            </section>
          )
        })}
        {worker.activities.length > 0 && (
          <section
            className="worker-sheet-section"
            aria-label={STRINGS.chat.workerInspector.liveActivity}
          >
            <h3>{STRINGS.chat.workerInspector.liveActivity}</h3>
            <ol className="worker-activity-list">
              {worker.activities.map((activity) => (
                <li key={activity.id}>
                  <div className="worker-activity-head">
                    <strong>{activity.title}</strong>
                    {activity.status !== undefined && (
                      <span className="activity-status">{activity.status}</span>
                    )}
                  </div>
                  {activity.text !== undefined && activity.text.trim() !== '' && (
                    <pre className="worker-activity-text">{activity.text}</pre>
                  )}
                </li>
              ))}
            </ol>
          </section>
        )}
      </aside>
    </div>
  )
}
