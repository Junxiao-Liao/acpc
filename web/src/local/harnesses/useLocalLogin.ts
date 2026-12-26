import { useCallback, useEffect, useRef, useState } from 'react'

import type { ShowMessage } from '../../interface/overlays/Toast'
import { useProblem } from '../../interface/overlays/useProblem'
import { STRINGS } from '../../strings'
import type { LocalApi, LoginStatus } from '../api'
import { errorMessage, requireData, requireSuccess } from '../api'

type LoginPollState = {
  cancelled: boolean
  timer?: ReturnType<typeof setTimeout>
}

function pollLoginAttempt(
  api: LocalApi,
  targetHarness: string,
  attemptId: string,
  state: LoginPollState,
  onStatus: (status: LoginStatus) => void,
) {
  let attempts = 0
  const step = async () => {
    if (state.cancelled || attempts >= 90) return
    attempts += 1
    try {
      const next = await api.pollLogin(targetHarness, attemptId)
      if (state.cancelled || next.status !== 200 || next.data === null) return
      onStatus(next.data.status)
      if (next.data.status.state === 'succeeded' || next.data.status.state === 'failed') return
    } catch {
      if (state.cancelled) return
    }
    state.timer = setTimeout(() => void step(), 1000)
  }
  state.timer = setTimeout(() => void step(), 1000)
}

export function useLocalLogin(
  api: LocalApi | undefined,
  report: ShowMessage,
  onSignedIn: (harness: string) => void,
) {
  const [attempt, setAttempt] = useState<{ harness: string; status: LoginStatus } | null>(null)
  const [starting, setStarting] = useState(false)
  const tell = useProblem(report)
  const pollRef = useRef<LoginPollState>({ cancelled: false })
  const signedIn = useRef(onSignedIn)
  signedIn.current = onSignedIn

  const stopPolling = useCallback(() => {
    pollRef.current.cancelled = true
    if (pollRef.current.timer !== undefined) clearTimeout(pollRef.current.timer)
  }, [])
  useEffect(() => stopPolling, [stopPolling])

  const start = async (harness: string) => {
    if (api === undefined || starting) return
    stopPolling()
    setStarting(true)
    tell(null)
    try {
      const started = requireData(requireSuccess(await api.startLogin(harness)))
      const state: LoginPollState = { cancelled: false }
      pollRef.current = state
      setAttempt({ harness, status: started.status })
      pollLoginAttempt(api, harness, started.attempt_id, state, (status) => {
        const done = status.state === 'succeeded'
        setAttempt(done ? null : { harness, status })
        if (done) signedIn.current(harness)
      })
    } catch (error) {
      tell(errorMessage(error, STRINGS.errors.local.startHarnessLogin))
    } finally {
      setStarting(false)
    }
  }
  const close = () => {
    stopPolling()
    setAttempt(null)
  }

  return { attempt, starting, start, close }
}
