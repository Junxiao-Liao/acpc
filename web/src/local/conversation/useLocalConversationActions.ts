import { useCallback, useState } from 'react'
import type { FormEvent } from 'react'

import type { Harness } from '../api'
import { replyError } from '../api'
import { getDraft } from '../../features/conversation/useDraft'
import type { PermissionDecision } from '../../hosted/auth/permissions'
import { STRINGS } from '../../strings'

type LocalConversationActionsOptions = {
  id: string
  active: boolean
  busy: boolean
  harnesses: Harness[]
  draft: string
  draftId: string
  setDraft: (value: string) => void
  setNotice: (value: string) => void
  onResume: () => Promise<boolean>
  refreshControls: () => Promise<void>
  switchTarget: string
  setSwitchTarget: (value: string) => void
  bridgeHost: string
  bridgeToken: string
  setBridgeToken: (value: string) => void
  setShowBridge: (value: boolean) => void
  setBridged: (value: boolean) => void
}

export function useLocalConversationActions({
  id,
  active,
  busy,
  harnesses,
  draft,
  draftId,
  setDraft,
  setNotice,
  onResume,
  refreshControls,
  switchTarget,
  setSwitchTarget,
  bridgeHost,
  bridgeToken,
  setBridgeToken,
  setShowBridge,
  setBridged,
}: LocalConversationActionsOptions) {
  const [sending, setSending] = useState(false)
  const [actionBusy, setActionBusy] = useState(false)

  const send = async (textOverride?: string): Promise<boolean> => {
    const api = window.acpcLocal
    const original = textOverride ?? draft
    if (api === undefined || sending || busy || original.trim() === '' || original.length > 3000) return false
    setSending(true)
    try {
      if (!active) {
        setNotice(STRINGS.works.localConversation.resumingBeforeSend)
        const resumed = await onResume()
        if (!resumed) {
          setNotice(STRINGS.errors.local.resumeSavedSessionDraftPreserved)
          return false
        }
      }
      const reply = await api.prompt(id, original)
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

  const stopTurn = useCallback(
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

  const switchHarness = async () => {
    const api = window.acpcLocal
    if (api === undefined || !active || switchTarget === '' || actionBusy) return
    setActionBusy(true)
    setNotice(STRINGS.works.localConversation.switchingHarness(switchTarget))
    try {
      const reply = await api.switchHarness(id, switchTarget)
      if (reply.status >= 200 && reply.status < 300) {
        setNotice(STRINGS.works.localConversation.switchedHarness(switchTarget))
        setSwitchTarget('')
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

  const connectBridge = async (event: FormEvent) => {
    event.preventDefault()
    const api = window.acpcLocal
    if (api === undefined || !active || actionBusy) return
    setActionBusy(true)
    try {
      const result = await api.bridgeConnect(
        id,
        switchTarget || harnesses[0]?.id || 'local',
        bridgeHost,
        bridgeToken,
      )
      if (result.ok) {
        setBridged(true)
        setShowBridge(false)
        setBridgeToken('')
        setNotice(STRINGS.works.localConversation.bridgeConnected)
      } else {
        setNotice(result.error ?? STRINGS.errors.local.connectRemoteBridge)
      }
    } finally {
      setActionBusy(false)
    }
  }

  const disconnectBridge = async () => {
    const api = window.acpcLocal
    if (api === undefined || actionBusy) return
    setActionBusy(true)
    try {
      await api.bridgeDisconnect(id)
      setBridged(false)
      setNotice(STRINGS.works.localConversation.bridgeDisconnected)
    } finally {
      setActionBusy(false)
    }
  }

  return {
    sending,
    actionBusy,
    send,
    decidePermission,
    stopTurn,
    switchHarness,
    connectBridge,
    disconnectBridge,
  }
}
