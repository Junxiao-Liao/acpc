import type { Dispatch, FormEvent, SetStateAction } from 'react'
import { STRINGS } from '../../strings'
import type {
  DelegationPolicy,
  LocalApi,
  LocalSettings,
  TierCandidate,
  TierMode,
  TierPreferencesInput,
  TierTarget,
} from '../api'
import { errorMessage, requireSuccess } from '../api'

type FusionTierSaveOptions = {
  api: LocalApi | undefined
  busy: boolean
  settings: LocalSettings
  tierMode: TierMode
  delegationPolicy: DelegationPolicy
  delegationTimeoutSecs: string
  includeSessionBrief: boolean
  leadHarness: string
  leadModel: string
  leadEffort: string
  middleHarness: string
  middleModel: string
  middleEffort: string
  workerHarness: string
  workerModel: string
  workerEffort: string
  tierTargets: TierTarget[]
  loadTierTargets: () => Promise<TierTarget[]>
  setTierTargets: Dispatch<SetStateAction<TierTarget[]>>
  setBusyAction: Dispatch<SetStateAction<string | null>>
  setStatus: Dispatch<SetStateAction<string>>
  onSaved: () => Promise<void>
}

function emptyToNull(value: string): string | null {
  const trimmed = value.trim()
  return trimmed === '' ? null : trimmed
}

function withFirstCandidate(
  saved: TierCandidate[] | undefined,
  harnessId: string,
  model: string,
  effort: string,
): TierCandidate[] {
  const [first, ...others] = saved ?? []
  const harness = emptyToNull(harnessId)
  if (harness === null) return others
  return [
    { ...first, harness_id: harness, model_id: emptyToNull(model), effort: emptyToNull(effort) },
    ...others,
  ]
}

function buildTierPreferenceBody(
  tier: TierPreferencesInput['tier'],
  harnessId: string,
  model: string,
  effort: string,
  tierTargets: TierTarget[],
): TierPreferencesInput | null {
  const modelId = emptyToNull(model)
  const thoughtLevel = emptyToNull(effort)
  const target = tierTargets.find(
    (candidate) => candidate.tier === tier && candidate.harness_id === harnessId,
  )
  const savedModel = target?.model_id ?? null
  const savedEffort = target?.effort ?? null
  if (modelId === null && thoughtLevel === null && savedModel === null && savedEffort === null)
    return null
  const body: TierPreferencesInput = { tier, harness_id: harnessId }
  if (target?.revision !== undefined) body.expected_revision = target.revision
  if (modelId !== null) body.model_id = modelId
  if (thoughtLevel !== null) body.thought_level = thoughtLevel
  else if (savedEffort !== null) body.thought_level = ''
  return body
}

function buildNextFusionSettings(options: FusionTierSaveOptions): LocalSettings {
  const parsedTimeout = Number.parseInt(options.delegationTimeoutSecs, 10)
  const isThreeTier = options.tierMode === 'three_tier'
  const hasWorkers = options.tierMode !== 'solo'
  return {
    ...options.settings,
    tier_mode: options.tierMode,
    delegation_policy: options.delegationPolicy,
    delegation_timeout_secs: Number.isFinite(parsedTimeout)
      ? Math.min(Math.max(parsedTimeout, 1), 86400)
      : 600,
    delegation_include_session_brief: options.includeSessionBrief,
    lead_harness: emptyToNull(options.leadHarness),
    lead_model: emptyToNull(options.leadModel),
    middle_candidates: isThreeTier
      ? withFirstCandidate(
          options.settings.middle_candidates,
          options.middleHarness,
          options.middleModel,
          options.middleEffort,
        )
      : options.settings.middle_candidates,
    worker_candidates: hasWorkers
      ? withFirstCandidate(
          options.settings.worker_candidates,
          options.workerHarness,
          options.workerModel,
          options.workerEffort,
        )
      : options.settings.worker_candidates,
    allow_automated_workers: hasWorkers,
  }
}

export function useFusionTierSave(options: FusionTierSaveOptions) {
  const {
    api,
    busy,
    tierTargets,
    loadTierTargets,
    setTierTargets,
    setBusyAction,
    setStatus,
    onSaved,
  } = options

  const saveTierPreference = async (
    tier: TierPreferencesInput['tier'],
    harnessId: string,
    model: string,
    effort: string,
  ) => {
    if (api === undefined || harnessId.trim() === '') return
    const body = buildTierPreferenceBody(tier, harnessId, model, effort, tierTargets)
    if (body !== null) requireSuccess(await api.setTierPreferences(body))
  }

  const save = async (event: FormEvent) => {
    event.preventDefault()
    if (api === undefined || busy) return
    setBusyAction('save-tiers')
    try {
      requireSuccess(await api.saveSettings(buildNextFusionSettings(options)))
      await saveTierPreference('lead', options.leadHarness, options.leadModel, options.leadEffort)
      setTierTargets(await loadTierTargets())
      await onSaved()
      setStatus(STRINGS.settings.fusion.savedTierSettings)
    } catch (error) {
      setStatus(errorMessage(error, STRINGS.errors.local.saveTierSettings))
    } finally {
      setBusyAction(null)
    }
  }

  return { save }
}
