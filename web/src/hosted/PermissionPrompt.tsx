import { useRef, useState } from 'react'

import type { PermissionCard, PermissionDecision } from './permissions'

export function PermissionPrompt({
  card,
  decide,
}: {
  card: PermissionCard
  decide: (id: string, decision: PermissionDecision) => Promise<boolean>
}) {
  const locked = useRef(false)
  const [busy, setBusy] = useState(false)
  const select = async (decision: PermissionDecision) => {
    if (locked.current) return
    locked.current = true
    setBusy(true)
    if (!(await decide(card.id, decision))) {
      locked.current = false
      setBusy(false)
    }
  }
  return (
    <article className="permission-prompt">
      <p>{card.title}</p>
      <div className="permission-options">
        {card.canApprove && (
          <button type="button" disabled={busy} onClick={() => void select('approve')}>
            Approve once
          </button>
        )}
        {card.canDeny && (
          <button type="button" className="quiet-button" disabled={busy} onClick={() => void select('deny')}>
            Deny
          </button>
        )}
        {card.canAlways && (
          <button type="button" className="quiet-button" disabled={busy} onClick={() => void select('always_this_session')}>
            Always this session
          </button>
        )}
        <button type="button" className="quiet-button" disabled={busy} onClick={() => void select('cancel')}>
          Cancel request
        </button>
      </div>
    </article>
  )
}
