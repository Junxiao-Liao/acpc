import { useRef, useState } from 'react'

import { Button } from '../../interface/actions/Button'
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
    <div className="flex flex-wrap gap-2 max-md:flex-col">
      {card.canApprove && (
        <Button variant="primary" disabled={busy} onClick={() => void select('approve')}>
          {STRINGS.chat.permission.approveOnce}
        </Button>
      )}
      {card.canAlways && (
        <Button disabled={busy} onClick={() => void select('always_this_session')}>
          {STRINGS.chat.permission.alwaysThisSession}
        </Button>
      )}
      {card.canDeny && (
        <Button disabled={busy} onClick={() => void select('deny')}>
          {STRINGS.chat.permission.deny}
        </Button>
      )}
      <Button variant="ghost" disabled={busy} onClick={() => void select('cancel')}>
        {STRINGS.chat.permission.cancelRequest}
      </Button>
    </div>
  )
}
