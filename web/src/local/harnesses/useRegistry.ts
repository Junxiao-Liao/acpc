import { useCallback, useEffect, useState } from 'react'

import { STRINGS } from '../../strings'
import type { LocalApi, RegistryAgentCandidate, RegistryCatalogSnapshot, Reply } from '../api'
import { errorMessage, requireData, requireSuccess } from '../api'

const FRESH_FOR_MS = 24 * 3_600_000

type Loading = () => Promise<Reply<RegistryCatalogSnapshot>>

const loaded = async (load: Loading) => requireData(requireSuccess(await load()))

type Registry = {
  agents: readonly RegistryAgentCandidate[] | null
  working: boolean
  problem: string | null
  load: () => void
}

export function useRegistry(api: LocalApi | undefined): Registry {
  const [agents, setAgents] = useState<readonly RegistryAgentCandidate[] | null>(null)
  const [working, setWorking] = useState(true)
  const [problem, setProblem] = useState<string | null>(null)

  const load = useCallback(async () => {
    if (api === undefined) return
    setWorking(true)
    setProblem(null)
    const known = await loaded(api.registryCatalog).catch(() => null)
    const syncedAt = known?.synced_at_ms ?? null
    if (known !== null && syncedAt !== null) setAgents(known.agents)
    try {
      if (syncedAt === null || Date.now() - syncedAt > FRESH_FOR_MS)
        setAgents((await loaded(api.syncRegistry)).agents)
    } catch (error) {
      if (syncedAt === null) setProblem(errorMessage(error, STRINGS.errors.local.reachRegistry))
    } finally {
      setWorking(false)
    }
  }, [api])
  useEffect(() => {
    void load()
  }, [load])

  return { agents, working, problem, load: () => void load() }
}
