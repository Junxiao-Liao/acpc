import { useEffect, useState } from 'react'
import { STRINGS } from '../../strings'
import type { Harness, RegistryCatalogSnapshot, SessionModel } from '../api'
import { deriveHarnessId, formatCommandLine } from './harnessFormHelpers'
import { useHarnessFormActions } from './useHarnessFormActions'
import { useHarnessProbeActions } from './useHarnessProbeActions'
import { useHarnessRegistryActions } from './useHarnessRegistryActions'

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

function visibleRegistryItems(
  catalog: RegistryCatalogSnapshot,
  harnesses: Harness[],
  filter: string,
) {
  const query = filter.trim().toLowerCase()
  return catalog.agents
    .filter((agent) => !harnesses.some((existing) => existing.id === agent.id))
    .filter(
      (agent) =>
        query === '' ||
        agent.id.toLowerCase().includes(query) ||
        agent.name.toLowerCase().includes(query) ||
        agent.description.toLowerCase().includes(query),
    )
}

function modelOptionsForForm(
  harnesses: Harness[],
  editingId: string | null,
  probedModels: SessionModel[],
) {
  return probedModels.length > 0
    ? probedModels
    : (harnesses.find((item) => item.id === editingId)?.models ?? [])
}

export function useHarnessesPanel({ harnesses, onChanged }: HarnessesPanelOptions) {
  const api = window.acpcLocal
  const [catalog, setCatalog] = useState<RegistryCatalogSnapshot>({
    synced_at_ms: null,
    agents: [],
  })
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
    const localApi = window.acpcLocal
    if (localApi === undefined) return
    void localApi.registryCatalog().then((reply) => {
      if (reply.status === 200 && reply.data !== null) setCatalog(reply.data)
    })
  }, [])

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
    setEnvText(
      Object.entries(item.env)
        .map(([key, value]) => `${key}=${value}`)
        .join('\n'),
    )
    setLoginText(item.login ? formatCommandLine(item.login.command, item.login.args) : '')
    setConsumerSub(item.consumer_subscription)
    setShowAdvanced(
      Object.keys(item.env).length > 0 || item.login !== null || item.consumer_subscription,
    )
    setProbeStatus('')
    setStatus(STRINGS.settings.harnesses.editing(item.id))
  }

  const { syncOfficialRegistry, saveResolvedAgent, handleRegistryPick } = useHarnessRegistryActions(
    {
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
    },
  )
  const { probeConfigured, probeForm } = useHarnessProbeActions({
    api,
    busy,
    editingId,
    idOverride,
    commandLine,
    defaultModel,
    envText,
    loginText,
    consumerSub,
    onChanged,
    setCommandLine,
    setDefaultModel,
    setProbedModels,
    setProbeStatus,
    setStatus,
    setBusyAction,
  })
  const { removeHarness, saveForm } = useHarnessFormActions({
    api,
    busy,
    editingId,
    idOverride,
    commandLine,
    defaultModel,
    envText,
    loginText,
    consumerSub,
    probedModels,
    onChanged,
    resetForm,
    setStatus,
    setBusyAction,
  })

  const registryItems = visibleRegistryItems(catalog, harnesses, filter)
  const derivedId = idOverride.trim() || deriveHarnessId(commandLine)
  const formModelOptions = modelOptionsForForm(harnesses, editingId, probedModels)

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
