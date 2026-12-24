import type { Dispatch, SetStateAction } from 'react'
import { STRINGS } from '../../strings'
import type {
  HarnessInput,
  LocalApi,
  RegistryAgentCandidate,
  RegistryCatalogSnapshot,
  SessionModel,
} from '../api'
import { errorMessage, requireData, requireSuccess } from '../api'
import { formatCommandLine } from './harnessFormHelpers'
import type { PendingConsent } from './useHarnessesPanel'

type HarnessRegistryActionsOptions = {
  api: LocalApi | undefined
  busy: boolean
  onChanged: () => Promise<void>
  setCatalog: Dispatch<SetStateAction<RegistryCatalogSnapshot>>
  setPendingConsent: Dispatch<SetStateAction<PendingConsent | null>>
  setEditingId: Dispatch<SetStateAction<string | null>>
  setIdOverride: Dispatch<SetStateAction<string>>
  setCommandLine: Dispatch<SetStateAction<string>>
  setDefaultModel: Dispatch<SetStateAction<string>>
  setProbedModels: Dispatch<SetStateAction<SessionModel[]>>
  setEnvText: Dispatch<SetStateAction<string>>
  setLoginText: Dispatch<SetStateAction<string>>
  setConsumerSub: Dispatch<SetStateAction<boolean>>
  setShowAdvanced: Dispatch<SetStateAction<boolean>>
  setStatus: Dispatch<SetStateAction<string>>
  setBusyAction: Dispatch<SetStateAction<string | null>>
}

export function useHarnessRegistryActions({
  api,
  busy,
  onChanged,
  setCatalog,
  setPendingConsent,
  setEditingId,
  setIdOverride,
  setCommandLine,
  setDefaultModel,
  setProbedModels,
  setEnvText,
  setLoginText,
  setConsumerSub,
  setShowAdvanced,
  setStatus,
  setBusyAction,
}: HarnessRegistryActionsOptions) {
  const syncOfficialRegistry = async () => {
    if (api === undefined || busy) return
    setBusyAction('sync')
    setStatus(STRINGS.settings.harnesses.syncingRegistry)
    try {
      const reply = requireData(requireSuccess(await api.syncRegistry()))
      setCatalog(reply)
      setStatus(STRINGS.settings.harnesses.syncedRegistry(reply.agents.length))
    } catch (error) {
      setStatus(errorMessage(error, STRINGS.errors.local.reachRegistry))
    } finally {
      setBusyAction(null)
    }
  }

  const saveResolvedAgent = async (agentId: string, command: string, args: string[]) => {
    if (api === undefined || busy) return
    setBusyAction(`add:${agentId}`)
    try {
      const payload: HarnessInput = {
        command,
        args,
        env: {},
        login: null,
        consumer_subscription: false,
        default_model: null,
      }
      requireSuccess(await api.saveHarness(agentId, payload))
      await onChanged()
      setPendingConsent(null)
      setStatus(STRINGS.settings.harnesses.addedAgent(agentId))
    } catch (error) {
      setStatus(errorMessage(error, STRINGS.settings.harnesses.addFailed(agentId)))
    } finally {
      setBusyAction(null)
    }
  }

  const handleRegistryPick = (agent: RegistryAgentCandidate) => {
    const resolution = agent.resolution
    if (resolution.kind === 'local_binary') {
      void saveResolvedAgent(agent.id, resolution.command, resolution.args)
      return
    }
    if (resolution.kind === 'package_runner') {
      setPendingConsent({
        id: agent.id,
        name: agent.name,
        runner: resolution.runner,
        packageName: resolution.package,
        command: resolution.command,
        args: resolution.args,
        runnerAvailable: resolution.runner_available,
      })
      return
    }
    setEditingId(null)
    setIdOverride(agent.id)
    setCommandLine(formatCommandLine(resolution.expected_binary ?? '', resolution.suggested_args))
    setDefaultModel('')
    setProbedModels([])
    setEnvText('')
    setLoginText('')
    setConsumerSub(false)
    setShowAdvanced(true)
    const link = agent.website ?? agent.repository
    setStatus(
      link
        ? STRINGS.settings.harnesses.prefilledWithGuide(agent.id, link)
        : STRINGS.settings.harnesses.prefilled(agent.id),
    )
  }

  return { syncOfficialRegistry, saveResolvedAgent, handleRegistryPick }
}
