import { useEffect, useState } from 'react'
import type { FormEvent } from 'react'

import type {
  Harness,
  HarnessInput,
  RegistryAgentCandidate,
  RegistryCatalogSnapshot,
  SessionModel,
} from '../api'
import { errorMessage, requireData, requireSuccess } from '../api'
import {
  buildHarnessFromForm,
  deriveHarnessId,
  formatCommandLine,
} from './harnessFormHelpers'
import { STRINGS } from '../../strings'

export type PendingConsent = {
  id: string
  name: string
  runner: string
  packageName: string
  command: string
  args: string[]
  runnerAvailable: boolean
}

type HarnessesPanelOptions = {
  harnesses: Harness[]
  onChanged: () => Promise<void>
}

export function useHarnessesPanel({ harnesses, onChanged }: HarnessesPanelOptions) {
  const api = window.acpcLocal
  const [catalog, setCatalog] = useState<RegistryCatalogSnapshot>({ synced_at_ms: null, agents: [] })
  const [filter, setFilter] = useState('')
  const [pendingConsent, setPendingConsent] = useState<PendingConsent | null>(null)
  const [editingId, setEditingId] = useState<string | null>(null)
  const [idOverride, setIdOverride] = useState('')
  const [commandLine, setCommandLine] = useState('')
  const [defaultModel, setDefaultModel] = useState('')
  const [probedModels, setProbedModels] = useState<SessionModel[]>([])
  const [envText, setEnvText] = useState('')
  const [loginText, setLoginText] = useState('')
  const [consumerSub, setConsumerSub] = useState(false)
  const [showAdvanced, setShowAdvanced] = useState(false)
  const [probeStatus, setProbeStatus] = useState('')
  const [status, setStatus] = useState('')
  const [busyAction, setBusyAction] = useState<string | null>(null)
  const busy = busyAction !== null

  useEffect(() => {
    if (api === undefined) return
    void api.registryCatalog().then((reply) => {
      if (reply.status === 200 && reply.data !== null) setCatalog(reply.data)
    })
  }, [api])

  const resetForm = () => {
    setEditingId(null)
    setIdOverride('')
    setCommandLine('')
    setDefaultModel('')
    setProbedModels([])
    setEnvText('')
    setLoginText('')
    setConsumerSub(false)
    setShowAdvanced(false)
    setProbeStatus('')
  }

  const loadForEdit = (item: Harness) => {
    setEditingId(item.id)
    setIdOverride(item.id)
    setCommandLine(formatCommandLine(item.command, item.args))
    setDefaultModel(item.default_model ?? '')
    setProbedModels(item.models ?? [])
    setEnvText(Object.entries(item.env).map(([key, value]) => `${key}=${value}`).join('\n'))
    setLoginText(item.login ? formatCommandLine(item.login.command, item.login.args) : '')
    setConsumerSub(item.consumer_subscription)
    setShowAdvanced(Object.keys(item.env).length > 0 || item.login !== null || item.consumer_subscription)
    setProbeStatus('')
    setStatus(STRINGS.settings.harnesses.editing(item.id))
  }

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
    setStatus(link ? STRINGS.settings.harnesses.prefilledWithGuide(agent.id, link) : STRINGS.settings.harnesses.prefilled(agent.id))
  }

  const probeConfigured = async (item: Harness) => {
    if (api === undefined || busy) return
    setBusyAction(`probe:${item.id}`)
    setStatus(STRINGS.settings.harnesses.probingHarness(item.id))
    try {
      const reply = requireData(
        requireSuccess(
          await api.probeHarness(
            {
              command: item.command,
              args: item.args,
              env: item.env,
              login: item.login,
              consumer_subscription: item.consumer_subscription,
              default_model: item.default_model,
            },
            item.id,
          ),
        ),
      )
      if (reply.ok) {
        await onChanged()
        const modelCount = reply.models?.length ?? 0
        setStatus(STRINGS.settings.harnesses.probeConfiguredSuccess(item.id, reply.summary, modelCount))
      } else {
        setStatus(STRINGS.settings.harnesses.probeFailedWithError(item.id, reply.error))
      }
    } catch (error) {
      setStatus(errorMessage(error, STRINGS.settings.harnesses.probeFailed(item.id)))
    } finally {
      setBusyAction(null)
    }
  }

  const probeForm = async () => {
    if (api === undefined || busy) return
    const built = buildHarnessFromForm({ idOverride, commandLine, defaultModel, envText, loginText, consumerSub })
    if (!built.ok) {
      setProbeStatus(built.error)
      return
    }
    setBusyAction('probe-form')
    setProbeStatus(STRINGS.settings.harnesses.testingHandshake)
    try {
      const targetId = editingId ?? undefined
      const reply = requireData(requireSuccess(await api.probeHarness(built.input, targetId)))
      if (reply.ok) {
        if (reply.resolved_command && reply.resolved_args) setCommandLine(formatCommandLine(reply.resolved_command, reply.resolved_args))
        if (reply.models && reply.models.length > 0) {
          setProbedModels(reply.models)
          if (defaultModel.trim() === '' && reply.current_model) setDefaultModel(reply.current_model)
        }
        if (targetId) await onChanged()
        setProbeStatus(STRINGS.settings.harnesses.probeOk(reply.summary))
      } else {
        setProbeStatus(STRINGS.settings.harnesses.probeStatusFailed(reply.error))
      }
    } catch (error) {
      setProbeStatus(errorMessage(error, STRINGS.settings.harnesses.handshakeFailed))
    } finally {
      setBusyAction(null)
    }
  }

  const removeHarness = async (targetId: string) => {
    if (api === undefined || busy) return
    setBusyAction(`remove:${targetId}`)
    try {
      requireSuccess(await api.deleteHarness(targetId))
      if (editingId === targetId) resetForm()
      await onChanged()
      setStatus(STRINGS.settings.harnesses.removed(targetId))
    } catch (error) {
      setStatus(errorMessage(error, STRINGS.settings.harnesses.removeFailed(targetId)))
    } finally {
      setBusyAction(null)
    }
  }

  const saveForm = async (event: FormEvent) => {
    event.preventDefault()
    if (api === undefined || busy) return
    const built = buildHarnessFromForm({ idOverride, commandLine, defaultModel, envText, loginText, consumerSub })
    if (!built.ok) {
      setStatus(built.error)
      return
    }
    setBusyAction('save-form')
    try {
      let inputToSave = built.input
      if (inputToSave.args.length === 0 && probedModels.length === 0) {
        try {
          const probe = await api.probeHarness(inputToSave)
          if (probe.status === 200 && probe.data?.ok && probe.data.resolved_args) {
            inputToSave = {
              ...inputToSave,
              command: probe.data.resolved_command ?? inputToSave.command,
              args: probe.data.resolved_args,
            }
          }
        } catch {
          void 0
        }
      }
      requireSuccess(await api.saveHarness(built.id, inputToSave))
      if (editingId !== null && editingId !== built.id) requireSuccess(await api.deleteHarness(editingId))
      await onChanged()
      resetForm()
      setStatus(STRINGS.settings.harnesses.savedHarness(built.id))
    } catch (error) {
      setStatus(errorMessage(error, STRINGS.errors.local.saveHarness))
    } finally {
      setBusyAction(null)
    }
  }

  const query = filter.trim().toLowerCase()
  const registryItems = catalog.agents
    .filter((agent) => !harnesses.some((existing) => existing.id === agent.id))
    .filter(
      (agent) =>
        query === '' ||
        agent.id.toLowerCase().includes(query) ||
        agent.name.toLowerCase().includes(query) ||
        agent.description.toLowerCase().includes(query),
    )
  const derivedId = idOverride.trim() || deriveHarnessId(commandLine)
  const formModelOptions = probedModels.length > 0
    ? probedModels
    : harnesses.find((item) => item.id === editingId)?.models ?? []

  return {
    catalog,
    filter,
    setFilter,
    pendingConsent,
    setPendingConsent,
    editingId,
    idOverride,
    setIdOverride,
    commandLine,
    setCommandLine,
    defaultModel,
    setDefaultModel,
    envText,
    setEnvText,
    loginText,
    setLoginText,
    consumerSub,
    setConsumerSub,
    showAdvanced,
    setShowAdvanced,
    probeStatus,
    status,
    busy,
    busyAction,
    registryItems,
    derivedId,
    formModelOptions,
    resetForm,
    loadForEdit,
    syncOfficialRegistry,
    saveResolvedAgent,
    handleRegistryPick,
    probeConfigured,
    probeForm,
    removeHarness,
    saveForm,
  }
}
