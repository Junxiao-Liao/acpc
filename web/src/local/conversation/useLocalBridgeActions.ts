import type { FormEvent } from 'react'
import type { Dispatch, SetStateAction } from 'react'

import type { Harness } from '../api'
import { STRINGS } from '../../strings'

type LocalBridgeActionsOptions = {
  id: string
  active: boolean
  actionBusy: boolean
  harnesses: Harness[]
  switchTarget: string
  bridgeHost: string
  bridgeToken: string
  setNotice: (value: string) => void
  setActionBusy: Dispatch<SetStateAction<boolean>>
  setBridgeToken: (value: string) => void
  setShowBridge: (value: boolean) => void
  setBridged: (value: boolean) => void
}

export function useLocalBridgeActions({
  id,
  active,
  actionBusy,
  harnesses,
  switchTarget,
  bridgeHost,
  bridgeToken,
  setNotice,
  setActionBusy,
  setBridgeToken,
  setShowBridge,
  setBridged,
}: LocalBridgeActionsOptions) {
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

  return { connectBridge, disconnectBridge }
}
