import { record } from '../projection/activityProjection'
import type { SessionEvent } from '../types'
import { type ApprovalContent, approvalContent, optionalText } from './approvalContent'

export type PermissionDecision = 'approve' | 'deny' | 'always_this_session' | 'cancel'
export type PermissionCard = {
  id: string
  title: string
  canApprove: boolean
  canDeny: boolean
  canAlways: boolean
  origin?: string
  content: ApprovalContent[]
  alwaysAppliesTo?: string
}
export type PermissionStatus = 'resolved' | 'already_resolved' | 'unknown' | 'invalid'

export function closesPermission(event: SessionEvent): boolean {
  return event.kind === 'permission_resolved' || event.kind === 'permission_withdrawn'
}

export function pendingPermissions(events: SessionEvent[]): PermissionCard[] {
  const pending = new Map<string, PermissionCard>()
  for (const event of events) {
    if (event.kind === 'permission_requested') {
      const card = record(event.card)
      if (typeof card?.decision_id !== 'string' || typeof card.title !== 'string') continue
      pending.set(card.decision_id, {
        id: card.decision_id,
        title: card.title,
        canApprove: card.can_approve === true,
        canDeny: card.can_deny === true,
        canAlways: card.can_always_this_session === true,
        origin: optionalText(card.origin),
        content: approvalContent(card.content),
        alwaysAppliesTo: optionalText(card.always_applies_to),
      })
    } else if (closesPermission(event) && typeof event.decision_id === 'string') {
      pending.delete(event.decision_id)
    }
  }
  return [...pending.values()]
}
