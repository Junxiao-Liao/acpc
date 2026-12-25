import { useEffect } from 'react'
import { create } from 'zustand'

import { STRINGS } from '../../strings'
import type { Harness, HarnessInput, HarnessProbeReply, LocalApi } from '../api'
import { errorMessage, requireData, requireSuccess } from '../api'

type HarnessCheck =
  | { state: 'checking' }
  | { state: 'ready' }
  | { state: 'signIn' }
  | { state: 'failed'; error: string }

export type HarnessState = HarnessCheck | { state: 'absent' }

const useChecks = create<{ checks: Readonly<Record<string, HarnessCheck>> }>(() => ({ checks: {} }))

let earlierChecks: Promise<void> = Promise.resolve()

const remember = (id: string, check: HarnessCheck) =>
  useChecks.setState(({ checks }) => ({ checks: { ...checks, [id]: check } }))

export const forgetCheck = (id: string) =>
  useChecks.setState(({ checks: { [id]: _, ...others } }) => ({ checks: others }))

export function launchOf(harness: Harness): HarnessInput {
  const { command, args, env, login, consumer_subscription, default_model } = harness
  return { command, args, env, login, consumer_subscription, default_model }
}

export async function probe(
  api: LocalApi,
  input: HarnessInput,
  id?: string,
): Promise<HarnessProbeReply> {
  try {
    return requireData(requireSuccess(await api.probeHarness(input, id)))
  } catch (error) {
    return { ok: false, error: errorMessage(error, STRINGS.harnesses.form.noAnswer) }
  }
}

function checkOf(reply: HarnessProbeReply): HarnessCheck {
  if (!reply.ok) return { state: 'failed', error: reply.error }
  return reply.sign_in_required === true ? { state: 'signIn' } : { state: 'ready' }
}

export function checkHarness(
  api: LocalApi,
  harness: Harness,
  onChecked: () => Promise<void>,
): Promise<void> {
  remember(harness.id, { state: 'checking' })
  earlierChecks = earlierChecks.then(async () => {
    const check = checkOf(await probe(api, launchOf(harness), harness.id))
    await onChecked().catch(() => {})
    remember(harness.id, check)
  })
  return earlierChecks
}

export function useHarnessStates(
  api: LocalApi | undefined,
  harnesses: readonly Harness[],
  onChecked: () => Promise<void>,
): (harness: Harness) => HarnessState {
  const checks = useChecks((state) => state.checks)
  useEffect(() => {
    if (api === undefined) return
    const known = useChecks.getState().checks
    for (const harness of harnesses)
      if (harness.installed !== false && known[harness.id] === undefined)
        void checkHarness(api, harness, onChecked)
  }, [api, harnesses, onChecked])
  return (harness) =>
    harness.installed === false
      ? { state: 'absent' }
      : (checks[harness.id] ?? { state: 'checking' })
}
