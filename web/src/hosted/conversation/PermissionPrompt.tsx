import { useRef, useState } from 'react'
import { STRINGS } from '../../strings'
import type { PermissionCard, PermissionDecision } from '../auth/permissions'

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
      <div className="permission-options">
        {card.canApprove && (
          <button type="button" disabled={busy} onClick={() => void select('approve')}>
            {STRINGS.chat.permission.approveOnce}
          </button>
        )}
        {card.canDeny && (
          <button
            type="button"
            className="quiet-button"
            disabled={busy}
            onClick={() => void select('deny')}
          >
            {STRINGS.chat.permission.deny}
          </button>
        )}
        {card.canAlways && (
          <button
            type="button"
            className="quiet-button"
            disabled={busy}
            onClick={() => void select('always_this_session')}
          >
            {STRINGS.chat.permission.alwaysThisSession}
          </button>
        )}
        <button
          type="button"
          className="quiet-button"
          disabled={busy}
          onClick={() => void select('cancel')}
        >
          {STRINGS.chat.permission.cancelRequest}
        </button>
      </div>
    </article>
  )
}
