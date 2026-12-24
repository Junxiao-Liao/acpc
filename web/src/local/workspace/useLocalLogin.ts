import type { Dispatch, SetStateAction } from 'react'
import { useCallback, useEffect, useRef, useState } from 'react'
import { STRINGS } from '../../strings'
import type { LocalApi, LoginStatus } from '../api'
import { errorMessage, requireData, requireSuccess } from '../api'

type LocalLoginOptions = {
  api: LocalApi | undefined
  harness: string
  mutate: (label: string, action: () => Promise<void>) => Promise<void> | void
  setNotice: Dispatch<SetStateAction<string>>
}

type LoginPollState = {
  cancelled: boolean
  timer?: ReturnType<typeof setTimeout>
}

function pollLoginAttempt(
  api: LocalApi,
  targetHarness: string,
  attemptId: string,
  state: LoginPollState,
  setLoginStatus: Dispatch<SetStateAction<LoginStatus | null>>,
) {
  let attempts = 0
  const step = async () => {
    if (state.cancelled || attempts >= 90) return
    attempts += 1
    try {
      const next = await api.pollLogin(targetHarness, attemptId)
      if (state.cancelled || next.status !== 200 || next.data === null) return
      setLoginStatus(next.data.status)
      if (next.data.status.state === 'succeeded' || next.data.status.state === 'failed') return
    } catch {
      if (state.cancelled) return
    }
    state.timer = setTimeout(() => void step(), 1000)
  }
  state.timer = setTimeout(() => void step(), 1000)
}

export function useLocalLogin({ api, harness, mutate, setNotice }: LocalLoginOptions) {
  const [loginStatus, setLoginStatus] = useState<LoginStatus | null>(null)
  const loginPollRef = useRef<LoginPollState>({ cancelled: false })

  const stopLoginPoll = useCallback(() => {
    loginPollRef.current.cancelled = true
    if (loginPollRef.current.timer !== undefined) {
      clearTimeout(loginPollRef.current.timer)
      loginPollRef.current.timer = undefined
    }
  }, [])

  useEffect(() => {
    return () => stopLoginPoll()
  }, [stopLoginPoll])

  const startLogin = () =>
    mutate(STRINGS.works.localWorkspace.startingLogin(harness), async () => {
      if (api === undefined || harness === '') return
      stopLoginPoll()
      const targetHarness = harness
      try {
        const reply = await api.startLogin(targetHarness)
        if (reply.status === 404) {
          setNotice(STRINGS.works.localWorkspace.noLoginConfigured(targetHarness))
          return
        }
        const started = requireData(requireSuccess(reply))
        setLoginStatus(started.status)
        const state: LoginPollState = { cancelled: false }
        loginPollRef.current = state
        pollLoginAttempt(api, targetHarness, started.attempt_id, state, setLoginStatus)
      } catch (error) {
        setNotice(errorMessage(error, STRINGS.errors.local.startHarnessLogin))
      }
    })

  return { loginStatus, setLoginStatus, startLogin, stopLoginPoll }
}
