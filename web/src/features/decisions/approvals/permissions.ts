import { type Fields, firstText, identifier, record } from '../../conversation/timeline/values'
import type { SessionEvent } from '../../conversation/types'
import { askerName } from '../../conversation/workers/workerName'
import { type ApprovalContent, approvalContent } from './approvalContent'

export type PermissionDecision = 'approve' | 'deny' | 'always_this_session' | 'cancel'

export type PermissionStatus = 'resolved' | 'already_resolved' | 'unknown' | 'invalid'

export type PermissionCard = {
  id: string
  title: string
  canApprove: boolean
  canDeny: boolean
  canAlways: boolean
  alwaysAppliesTo?: string
  allowsWebForResearch: boolean
  origin?: string
  content: readonly ApprovalContent[]
}

function permissionCard(id: string, card: Fields): PermissionCard {
  const origin = firstText(card.origin)
  const allowsWebForResearch = card.web_for_research === true
  return {
    id,
    title: String(card.title),
    canApprove: card.can_approve === true,
    canDeny: card.can_deny === true,
    canAlways: card.can_always_this_session === true,
    alwaysAppliesTo: firstText(card.always_applies_to),
    allowsWebForResearch,
    origin: allowsWebForResearch || origin === undefined ? undefined : askerName(origin),
    content: approvalContent(card.content),
  }
}

export function pendingPermissions(events: readonly SessionEvent[]): PermissionCard[] {
  const pending = new Map<string, Fields>()
  for (const event of events) {
    if (event.kind === 'permission_requested') {
      const card = record(event.card)
      const id = identifier(card?.decision_id)
      if (card !== null && id !== null && typeof card.title === 'string') pending.set(id, card)
    } else if (event.kind === 'permission_resolved' || event.kind === 'permission_withdrawn')
      pending.delete(String(event.decision_id))
  }
  return [...pending].map(([id, card]) => permissionCard(id, card))
}
