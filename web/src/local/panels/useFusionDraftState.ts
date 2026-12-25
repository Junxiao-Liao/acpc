import { useCallback, useState } from 'react'
import { STRINGS } from '../../strings'
import type { DelegationPolicy, Harness, LocalSettings, TierMode, TierTarget } from '../api'
import { requireData, requireSuccess } from '../api'
import { useFusionDraftSync } from './useFusionDraftSync'

export function useFusionDraftState(
  harnesses: Harness[],
  settings: LocalSettings,
  initialTab: 'tiers' | 'models',
) {
  const api = window.acpcLocal
  const fallback = harnesses[0]?.id ?? ''
  const [tab, setTab] = useState<'tiers' | 'models'>(initialTab)
  const [tierMode, setTierMode] = useState<TierMode>(settings.tier_mode)
  const [delegationPolicy, setDelegationPolicy] = useState<DelegationPolicy>(
    settings.delegation_policy ?? 'flexible',
  )
  const [delegationTimeoutSecs, setDelegationTimeoutSecs] = useState(
    String(settings.delegation_timeout_secs ?? 600),
  )
  const [includeSessionBrief, setIncludeSessionBrief] = useState(
    settings.delegation_include_session_brief ?? true,
  )
  const [leadHarness, setLeadHarness] = useState(settings.lead_harness ?? fallback)
  const [leadModel, setLeadModel] = useState(settings.lead_model ?? '')
  const [leadEffort, setLeadEffort] = useState('')
  const [middleHarness, setMiddleHarness] = useState(
    settings.middle_candidates?.[0]?.harness_id ?? fallback,
  )
  const [middleModel, setMiddleModel] = useState(settings.middle_candidates?.[0]?.model_id ?? '')
  const [middleEffort, setMiddleEffort] = useState('')
  const [workerHarness, setWorkerHarness] = useState(
    settings.worker_candidates?.[0]?.harness_id ?? fallback,
  )
  const [workerModel, setWorkerModel] = useState(settings.worker_candidates?.[0]?.model_id ?? '')
  const [workerEffort, setWorkerEffort] = useState('')
  const [tierTargets, setTierTargets] = useState<TierTarget[]>([])
  const [harnessDraftModels, setHarnessDraftModels] = useState<Record<string, string>>({})
  const [status, setStatus] = useState('')
  const [busyAction, setBusyAction] = useState<string | null>(null)
  const busy = busyAction !== null

  const loadTierTargets = useCallback(async (): Promise<TierTarget[]> => {
    const localApi = window.acpcLocal
    if (localApi === undefined) return []
    try {
      return requireData(requireSuccess(await localApi.tierTargets())).targets
    } catch {
      return []
    }
  }, [])

  useFusionDraftSync({
    harnesses,
    settings,
    initialTab,
    fallback,
    tierTargets,
    loadTierTargets,
    setTab,
    setTierMode,
    setDelegationPolicy,
    setDelegationTimeoutSecs,
    setIncludeSessionBrief,
    setLeadHarness,
    setLeadModel,
    setLeadEffort,
    setMiddleHarness,
    setMiddleModel,
    setMiddleEffort,
    setWorkerHarness,
    setWorkerModel,
    setWorkerEffort,
    setTierTargets,
    setHarnessDraftModels,
  })

  const harnessById = (id: string) => harnesses.find((h) => h.id === id)
  const inheritedPlaceholder = (id: string) => {
    const defaultModel = harnessById(id)?.default_model
    return defaultModel
      ? STRINGS.settings.fusion.inherits(defaultModel)
      : STRINGS.settings.fusion.agentDefault
  }
  const effortOptionsFor = (harnessId: string, modelId: string) => {
    const harness = harnessById(harnessId)
    const explicit = modelId.trim()
    const effectiveModel = explicit !== '' ? explicit : (harness?.default_model ?? '')
    const modelOptions =
      effectiveModel !== '' ? harness?.model_effort_options?.[effectiveModel] : undefined
    return modelOptions !== undefined && modelOptions.length > 0
      ? modelOptions
      : (harness?.effort_options ?? [])
  }
  const changeLeadHarness = (value: string) => {
    setLeadHarness(value)
    setLeadModel('')
    setLeadEffort('')
  }
  const changeMiddleHarness = (value: string) => {
    setMiddleHarness(value)
    setMiddleModel('')
    setMiddleEffort('')
  }
  const changeWorkerHarness = (value: string) => {
    setWorkerHarness(value)
    setWorkerModel('')
    setWorkerEffort('')
  }
  const consumerFlagged = harnesses
    .filter(
      (h) =>
        h.consumer_subscription &&
        ((tierMode === 'three_tier' && h.id === middleHarness) ||
          (tierMode !== 'solo' && h.id === workerHarness)),
    )
    .map((h) => h.id)

  return {
    api,
    tab,
    setTab,
    tierMode,
    setTierMode,
    delegationPolicy,
    setDelegationPolicy,
    delegationTimeoutSecs,
    setDelegationTimeoutSecs,
    includeSessionBrief,
    setIncludeSessionBrief,
    leadHarness,
    leadModel,
    leadEffort,
    setLeadModel,
    setLeadEffort,
    changeLeadHarness,
    middleHarness,
    middleModel,
    middleEffort,
    setMiddleModel,
    setMiddleEffort,
    changeMiddleHarness,
    workerHarness,
    workerModel,
    workerEffort,
    setWorkerModel,
    setWorkerEffort,
    changeWorkerHarness,
    tierTargets,
    setTierTargets,
    loadTierTargets,
    harnessDraftModels,
    setHarnessDraftModels,
    status,
    setStatus,
    busy,
    busyAction,
    setBusyAction,
    consumerFlagged,
    inheritedPlaceholder,
    effortOptionsFor,
  }
}
