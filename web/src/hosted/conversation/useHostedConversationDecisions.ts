import { useMemo } from 'react'
import { pendingPermissions } from '../auth/permissions'
import { pendingForms } from '../projection/formProjection'
import { projectSecretTurns } from '../projection/turnProjection'
import type { SessionEvent } from '../types'

export function useHostedConversationDecisions(interactive: boolean, liveEvents: SessionEvent[]) {
  const approvals = useMemo(
    () => (interactive ? pendingPermissions(liveEvents) : []),
    [interactive, liveEvents],
  )
  const forms = useMemo(
    () => (interactive ? pendingForms(liveEvents) : []),
    [interactive, liveEvents],
  )
  const turns = useMemo(() => projectSecretTurns(liveEvents), [liveEvents])
  return { approvals, forms, turns, activeTurn: turns.active !== null }
}
