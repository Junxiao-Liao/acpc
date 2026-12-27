import { useEffect, useMemo, useState } from 'react'

import type { SignInStatus } from '../../features/sign-in/SignInSteps'
import { STRINGS } from '../../strings'
import { failureWithReason } from '../catalog/api'
import type { modelSettingsApi } from './api'

const TIME_BETWEEN_LOOKS_MS = 1500

const isOver = ({ state }: SignInStatus): boolean => state === 'succeeded' || state === 'failed'
const pause = () => new Promise((resolve) => setTimeout(resolve, TIME_BETWEEN_LOOKS_MS))

export function useSignIn(
  api: ReturnType<typeof modelSettingsApi>,
  harness: string,
  signIn: string,
  onSignedIn: () => void,
) {
  const attempt = useMemo(() => api.signIn(harness, signIn), [api, harness, signIn])
  const [status, setStatus] = useState<SignInStatus>({ state: 'pending' })

  useEffect(() => {
    let current = true
    let latest: SignInStatus = { state: 'pending' }
    const show = (next: SignInStatus) => {
      if (!current) return
      latest = next
      setStatus(next)
    }
    const follow = async () => {
      await Promise.resolve()
      if (!current) return
      try {
        show(await attempt.start())
      } catch (error) {
        const failure = STRINGS.administration.models.signInNotStarted
        show({ state: 'failed', message: failureWithReason(failure, error) })
      }
      while (current && !isOver(latest)) {
        await pause()
        if (current) await attempt.look().then(show, () => undefined)
      }
    }
    void follow()
    return () => {
      current = false
      if (!isOver(latest)) void attempt.end().catch(() => undefined)
    }
  }, [attempt])

  const signedIn = status.state === 'succeeded'
  useEffect(() => {
    if (signedIn) onSignedIn()
  }, [signedIn, onSignedIn])

  return { status, answer: attempt.answer }
}
