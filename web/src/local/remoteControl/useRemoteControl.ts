import { useCallback, useEffect, useMemo, useState } from 'react'

import { STRINGS } from '../../strings'
import type { BridgeStatus } from '../api'
import { NO_ACCOUNT, readAccount } from './remoteAccount'

const FAILED = STRINGS.errors.local.connectRemoteBridge

export function useRemoteControl(id: string, active: boolean, harness: string) {
  const [status, setStatus] = useState<BridgeStatus | null>(null)
  const [account, setAccount] = useState(NO_ACCOUNT)
  const [asking, setAsking] = useState(false)
  const [connecting, setConnecting] = useState(false)
  const [problem, setProblem] = useState<string | null>(null)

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

  const connect = useCallback(async (): Promise<string | null> => {
    setConnecting(true)
    try {
      const answer = await window.acpcLocal?.bridgeConnect(id, harness)
      return answer?.ok === true ? null : (answer?.error ?? FAILED)
    } catch {
      return FAILED
    } finally {
      setConnecting(false)
    }
  }, [id, harness])

  const start = useCallback(async () => {
    const known = await readAccount()
    const refused = known.hasToken ? await connect() : null
    if (known.hasToken && refused === null) return
    setAccount(refused === null ? known : await readAccount())
    setProblem(refused)
    setAsking(true)
  }, [connect])

  const stop = useCallback(() => {
    void window.acpcLocal?.bridgeDisconnect(id).catch(() => {})
  }, [id])

  const close = useCallback(() => setAsking(false), [])

  return useMemo(
    () => ({ status, account, asking, connecting, problem, start, close, connect, stop }),
    [status, account, asking, connecting, problem, start, close, connect, stop],
  )
}

export type RemoteControl = ReturnType<typeof useRemoteControl>
