import { useCallback, useEffect, useRef, useState } from 'react'

import type { ShowMessage } from '../../interface/overlays/Toast'
import { useProblem } from '../../interface/overlays/useProblem'
import { STRINGS } from '../../strings'
import type { LocalApi, LoginStatus } from '../api'
import { errorMessage, requireData, requireSuccess } from '../api'

const ASK_EVERY_MS = 1000
const FAILED_ANSWERS_THAT_END_IT = 3

type LoginAttempt = { harness: string; id: string; status: LoginStatus }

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
  let failedAnswers = 0
  const ask = async (): Promise<LoginStatus | null> => {
    try {
      const { status } = requireData(requireSuccess(await api.pollLogin(targetHarness, attemptId)))
      failedAnswers = 0
      return status
    } catch (error) {
      failedAnswers += 1
      if (failedAnswers < FAILED_ANSWERS_THAT_END_IT) return null
      return { state: 'failed', message: errorMessage(error, STRINGS.errors.local.hostMalformed) }
    }
  }
  const step = async () => {
    const status = await ask()
    if (state.cancelled) return
    if (status !== null) onStatus(status)
    if (status?.state === 'succeeded' || status?.state === 'failed') return
    state.timer = setTimeout(() => void step(), ASK_EVERY_MS)
  }
  state.timer = setTimeout(() => void step(), ASK_EVERY_MS)
}

export function useLocalLogin(
  api: LocalApi | undefined,
  report: ShowMessage,
  onSignedIn: (harness: string) => void,
) {
  const [attempt, setAttempt] = useState<LoginAttempt | null>(null)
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
      const begun = { harness, id: started.attempt_id }
      setAttempt({ ...begun, status: started.status })
      pollLoginAttempt(api, harness, started.attempt_id, state, (status) => {
        const done = status.state === 'succeeded'
        setAttempt(done ? null : { ...begun, status })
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
    if (attempt !== null) void api?.cancelLogin(attempt.harness, attempt.id).catch(() => {})
  }

  return { attempt, starting, start, close }
}
