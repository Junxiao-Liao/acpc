import { useRef, useState } from 'react'

import { Button } from '../../interface/actions/Button'
import { STRINGS } from '../../strings'
import { useConversationContext } from '../conversation/ConversationContext'
import { rememberedText } from './approvalText'
import type { PermissionCard, PermissionDecision } from './permissions'

const TEXT = STRINGS.chat.permission

export type DecidePermission = (id: string, decision: PermissionDecision) => Promise<boolean>

export function usePermissionDecision(id: string, decide: DecidePermission) {
  const locked = useRef(false)
  const [busy, setBusy] = useState(false)
  const choose = async (decision: PermissionDecision) => {
    if (locked.current) return
    locked.current = true
    setBusy(true)
    if (await decide(id, decision)) return
    locked.current = false
    setBusy(false)
  }
  return { busy, choose: (decision: PermissionDecision) => void choose(decision) }
}

export function ApprovalAnswers({
  card,
  busy,
  choose,
}: {
  card: PermissionCard
  busy: boolean
  choose: (decision: PermissionDecision) => void
}) {
  const { folder } = useConversationContext()
  const remembered = rememberedText(card, folder)
  const always = remembered === undefined ? TEXT.alwaysThisSession : TEXT.alwaysAllow(remembered)
  return (
    <div className="flex flex-wrap items-center gap-2 max-md:flex-col max-md:items-stretch">
      {card.canApprove && (
        <Button data-answer variant="primary" disabled={busy} onClick={() => choose('approve')}>
          {TEXT.approveOnce}
        </Button>
      )}
      {card.canAlways && (
        <Button
          data-answer
          disabled={busy}
          className="h-auto min-h-9 max-w-full shrink py-1.5 whitespace-normal wrap-anywhere touch:h-auto touch:min-h-11"
          onClick={() => choose('always_this_session')}
        >
          {always}
        </Button>
      )}
      {card.canDeny && (
        <Button data-answer disabled={busy} onClick={() => choose('deny')}>
          {TEXT.deny}
        </Button>
      )}
    </div>
  )
}
