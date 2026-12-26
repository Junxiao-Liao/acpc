import { useCallback, useState } from 'react'
import type { ResearchRequest } from '../../features/conversation/research/researchTypes'
import { getDraft } from '../../features/conversation/useDraft'
import type { PermissionDecision } from '../../features/decisions/approvals/permissions'
import { STRINGS } from '../../strings'
import { type Continued, replyError } from '../api'

type LocalConversationActionsOptions = {
  id: string
  active: boolean
  busy: boolean
  draft: string
  draftId: string
  setDraft: (value: string) => void
  setNotice: (value: string) => void
  onResume: () => Promise<Continued>
  refreshControls: () => Promise<void>
}

async function ensureSessionActive(
  active: boolean,
  onResume: () => Promise<Continued>,
  setNotice: (value: string) => void,
): Promise<boolean> {
  if (active) return true
  const continued = await onResume()
  if (continued === 'failed') setNotice(STRINGS.errors.local.resumeSavedSessionDraftPreserved)
  return continued === 'here'
}

function canSendLocalMessage(
  api: typeof window.acpcLocal,
  sending: boolean,
  busy: boolean,
  original: string,
): api is NonNullable<typeof window.acpcLocal> {
  return api !== undefined && !sending && !busy && original.trim() !== ''
}

export function useLocalConversationActions({
  id,
  active,
  busy,
  draft,
  draftId,
  setDraft,
  setNotice,
  onResume,
  refreshControls,
}: LocalConversationActionsOptions) {
  const [sending, setSending] = useState(false)
  const [actionBusy, setActionBusy] = useState(false)

  const send = async (textOverride?: string, research?: ResearchRequest): Promise<boolean> => {
    const api = window.acpcLocal
    const original = textOverride ?? draft
    if (!canSendLocalMessage(api, sending, busy, original)) return false
    setSending(true)
    try {
      if (!(await ensureSessionActive(active, onResume, setNotice))) return false
      const reply = await api.prompt(id, original, research)
      if (reply.status === 202) {
        if (getDraft(draftId) === original) setDraft('')
        setNotice('')
        return true
      }
      setNotice(replyError(reply, STRINGS.errors.local.sendMessage))
      return false
    } catch {
      setNotice(STRINGS.errors.local.sendMessage)
      return false
    } finally {
      setSending(false)
    }
  }

  const decidePermission = useCallback(
    async (decisionId: string, decision: PermissionDecision): Promise<boolean> => {
      const api = window.acpcLocal
      if (api === undefined || !active) return false
      try {
        const reply = await api.resolvePermission(id, decisionId, decision)
        if (reply.status >= 200 && reply.status < 300) return true
        setNotice(replyError(reply, STRINGS.errors.local.recordApprovalDecision))
        return false
      } catch {
        setNotice(STRINGS.errors.local.recordApprovalDecision)
        return false
      }
    },
    [active, id, setNotice],
  )

  const cancelTurn = useCallback(
    async (turnId: string): Promise<boolean> => {
      const api = window.acpcLocal
      if (api === undefined || !active) return false
      try {
        const reply = await api.cancelTurn(id, turnId)
        return reply.status >= 200 && reply.status < 300 && reply.data?.requested === true
      } catch {
        return false
      }
    },
    [active, id],
  )

  const switchHarness = async (switchTarget: string) => {
    const api = window.acpcLocal
    if (api === undefined || !active || actionBusy) return
    setActionBusy(true)
    setNotice('')
    try {
      const reply = await api.switchHarness(id, switchTarget)
      if (reply.status >= 200 && reply.status < 300) {
        await refreshControls()
      } else {
        setNotice(replyError(reply, STRINGS.errors.local.switchHarnessTurnOrTarget))
      }
    } catch {
      setNotice(STRINGS.errors.local.switchHarness)
    } finally {
      setActionBusy(false)
    }
  }

  return {
    sending,
    actionBusy,
    send,
    decidePermission,
    cancelTurn,
    switchHarness,
  }
}
