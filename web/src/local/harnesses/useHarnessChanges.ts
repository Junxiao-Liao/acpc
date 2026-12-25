import { useState } from 'react'

import { harnessName } from '../../features/models/agentNames'
import { STRINGS } from '../../strings'
import type { HarnessInput, LocalApi } from '../api'
import { errorMessage, requireSuccess } from '../api'
import { forgetCheck } from './harnessChecks'

const PLAIN: Omit<HarnessInput, 'command' | 'args'> = {
  env: {},
  login: null,
  consumer_subscription: false,
  default_model: null,
}

export function useHarnessChanges(
  api: LocalApi | undefined,
  refresh: () => Promise<void>,
  report: (message: string, type?: 'error') => void,
) {
  const [working, setWorking] = useState<string | null>(null)

  const change = async (id: string, failure: string, action: (api: LocalApi) => Promise<void>) => {
    if (api === undefined || working !== null) return false
    setWorking(id)
    try {
      await action(api)
      forgetCheck(id)
      await refresh()
      return true
    } catch (error) {
      report(errorMessage(error, failure), 'error')
      return false
    } finally {
      setWorking(null)
    }
  }

  const add = (id: string, command: string, args: string[]) =>
    change(id, STRINGS.harnesses.addFailed(harnessName(id)), async (local) => {
      requireSuccess(await local.saveHarness(id, { ...PLAIN, command, args }))
    })

  const save = (id: string, input: HarnessInput, earlierId?: string) =>
    change(id, STRINGS.errors.local.saveHarness, async (local) => {
      requireSuccess(await local.saveHarness(id, input))
      if (earlierId !== undefined && earlierId !== id)
        requireSuccess(await local.deleteHarness(earlierId))
    })

  const remove = (id: string) =>
    change(id, STRINGS.harnesses.removeFailed(harnessName(id)), async (local) => {
      requireSuccess(await local.deleteHarness(id))
    })

  return { working, add, save, remove }
}

export type HarnessChanges = ReturnType<typeof useHarnessChanges>
