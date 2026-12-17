import { useRef } from 'react'

import { useSheetDismiss } from '../useSheetDismiss'
import { UsageBadge } from '../../hosted/UsageBadge'
import type { SessionEvent } from './types'
import type { WorkerNode } from './workers'

export function DetailsInspector({
  events,
  workers,
  onClose,
}: {
  events: SessionEvent[]
  workers: WorkerNode[]
  onClose: () => void
}) {
  const closeRef = useRef<HTMLButtonElement>(null)
  useSheetDismiss(onClose, closeRef)
  return (
    <section className="create-panel" aria-label="Conversation details">
      <div className="panel-header-row">
        <strong>Workers and usage</strong>
        <button ref={closeRef} type="button" className="quiet-button" onClick={onClose}>
          Close
        </button>
      </div>
      <UsageBadge events={events} />
      {workers.length === 0 ? (
        <p className="muted-block">No worker activity yet.</p>
      ) : (
        <ul className="nav-list">
          {workers.map((worker) => (
            <li key={worker.id} className="muted-block">
              <strong>{worker.title}</strong> [{worker.status}] {worker.summary}
              {worker.effort !== undefined && <span className="muted-inline"> · {worker.effort}</span>}
            </li>
          ))}
        </ul>
      )}
    </section>
  )
}
