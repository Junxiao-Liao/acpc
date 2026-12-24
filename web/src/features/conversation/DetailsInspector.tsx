import { useRef } from 'react'
import { UsageBadge } from '../../hosted/conversation/UsageBadge'
import { STRINGS } from '../../strings'
import { useSheetDismiss } from '../useSheetDismiss'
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
    <section className="create-panel" aria-label={STRINGS.chat.details.conversationDetails}>
      <div className="panel-header-row">
        <strong>{STRINGS.chat.details.workersAndUsage}</strong>
        <button ref={closeRef} type="button" className="quiet-button" onClick={onClose}>
          {STRINGS.common.actions.close}
        </button>
      </div>
      <UsageBadge events={events} />
      {workers.length === 0 ? (
        <p className="muted-block">{STRINGS.chat.details.noWorkerActivity}</p>
      ) : (
        <ul className="nav-list">
          {workers.map((worker) => (
            <li key={worker.id} className="muted-block">
              <strong>{worker.title}</strong>
              {STRINGS.chat.details.statusSummary(worker.status, worker.summary)}
              {worker.effort !== undefined && (
                <span className="muted-inline">
                  {STRINGS.chat.details.effortSuffix(worker.effort)}
                </span>
              )}
            </li>
          ))}
        </ul>
      )}
    </section>
  )
}
