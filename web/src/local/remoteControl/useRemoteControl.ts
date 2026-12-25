import { useCallback, useEffect, useMemo, useState } from 'react'

import { STRINGS } from '../../strings'
import type { BridgeAccount, BridgeStatus } from '../api'

const FAILED = STRINGS.errors.local.connectRemoteBridge
const NO_ACCOUNT: BridgeAccount = { address: '', hasToken: false }

export function useRemoteControl(id: string, active: boolean, harness: string) {
  const [status, setStatus] = useState<BridgeStatus | null>(null)
  const [account, setAccount] = useState(NO_ACCOUNT)
  const [asking, setAsking] = useState(false)

  useEffect(() => {
    const api = window.acpcLocal
    setStatus(null)
    if (api === undefined || !active) return
    let watching = true
    const show = (next: BridgeStatus | null) => {
      if (watching) setStatus(next)
    }
    const unwatch = api.watchBridge(id, show)
    void api
      .bridgeStatus(id)
      .then(show)
      .catch(() => {})
    return () => {
      watching = false
      unwatch()
    }
  }, [active, id])

  const ask = useCallback(() => {
    void Promise.resolve(window.acpcLocal?.bridgeAccount())
      .then((known) => setAccount(known ?? NO_ACCOUNT))
      .catch(() => {})
      .finally(() => setAsking(true))
  }, [])

  const connect = useCallback(
    async (address: string, token: string): Promise<string | null> => {
      try {
        const answer = await window.acpcLocal?.bridgeConnect(id, harness, address, token)
        return answer?.ok === true ? null : (answer?.error ?? FAILED)
      } catch {
        return FAILED
      }
    },
    [id, harness],
  )

  const stop = useCallback(() => {
    void window.acpcLocal?.bridgeDisconnect(id).catch(() => {})
  }, [id])

  const close = useCallback(() => setAsking(false), [])

  return useMemo(
    () => ({ status, account, asking, ask, close, connect, stop }),
    [status, account, asking, ask, close, connect, stop],
  )
}

export type RemoteControl = ReturnType<typeof useRemoteControl>
