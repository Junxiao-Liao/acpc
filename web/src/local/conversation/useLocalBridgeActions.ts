import type { Dispatch, SetStateAction } from 'react'
import { STRINGS } from '../../strings'

type LocalBridgeActionsOptions = {
  id: string
  active: boolean
  actionBusy: boolean
  harness: string
  setNotice: (value: string) => void
  setActionBusy: Dispatch<SetStateAction<boolean>>
  setBridged: (value: boolean) => void
}

export function useLocalBridgeActions({
  id,
  active,
  actionBusy,
  harness,
  setNotice,
  setActionBusy,
  setBridged,
}: LocalBridgeActionsOptions) {
  const connectBridge = async (address: string, token: string): Promise<string | null> => {
    const api = window.acpcLocal
    if (api === undefined || !active || actionBusy) return STRINGS.errors.local.connectRemoteBridge
    setActionBusy(true)
    try {
      const result = await api.bridgeConnect(id, harness, address, token)
      if (!result.ok) return result.error ?? STRINGS.errors.local.connectRemoteBridge
      setBridged(true)
      setNotice('')
      return null
    } catch {
      return STRINGS.errors.local.connectRemoteBridge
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
    } finally {
      setActionBusy(false)
    }
  }

  return { connectBridge, disconnectBridge }
}
