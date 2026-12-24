import type { FormEvent } from 'react'
import type { Dispatch, SetStateAction } from 'react'

import type {
  DelegationPolicy,
  LocalApi,
  LocalSettings,
  TierMode,
  TierPreferencesInput,
  TierTarget,
} from '../api'
import { errorMessage, requireSuccess } from '../api'
import { STRINGS } from '../../strings'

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

export function useFusionTierSave(options: FusionTierSaveOptions) {
  const {
    api,
    busy,
    settings,
    tierMode,
    delegationPolicy,
    delegationTimeoutSecs,
    includeSessionBrief,
    leadHarness,
    leadModel,
    leadEffort,
    middleHarness,
    middleModel,
    middleEffort,
    workerHarness,
    workerModel,
    workerEffort,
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
    const modelId = emptyToNull(model)
    const thoughtLevel = emptyToNull(effort)
    const target = tierTargets.find((candidate) => candidate.tier === tier && candidate.harness_id === harnessId)
    const hasSavedValues = target !== undefined && ((target.model_id ?? null) !== null || (target.effort ?? null) !== null)
    if (modelId === null && thoughtLevel === null && !hasSavedValues) return
    const body: TierPreferencesInput = { tier, harness_id: harnessId }
    if (target?.revision !== undefined) body.expected_revision = target.revision
    if (modelId !== null) body.model_id = modelId
    if (thoughtLevel !== null) body.thought_level = thoughtLevel
    else if ((target?.effort ?? null) !== null) body.thought_level = ''
    requireSuccess(await api.setTierPreferences(body))
  }

  const save = async (event: FormEvent) => {
    event.preventDefault()
    if (api === undefined || busy) return
    setBusyAction('save-tiers')
    try {
      const parsedTimeout = Number.parseInt(delegationTimeoutSecs, 10)
      const next: LocalSettings = {
        ...settings,
        tier_mode: tierMode,
        delegation_policy: delegationPolicy,
        delegation_timeout_secs: Number.isFinite(parsedTimeout) ? Math.min(Math.max(parsedTimeout, 1), 86400) : 600,
        delegation_include_session_brief: includeSessionBrief,
        lead_harness: emptyToNull(leadHarness),
        lead_model: emptyToNull(leadModel),
        middle_harness: tierMode === 'three_tier' ? emptyToNull(middleHarness) : null,
        middle_model: tierMode === 'three_tier' ? emptyToNull(middleModel) : null,
        worker_harness: tierMode !== 'solo' ? emptyToNull(workerHarness) : null,
        worker_model: tierMode !== 'solo' ? emptyToNull(workerModel) : null,
        allow_automated_workers: tierMode !== 'solo',
      }
      requireSuccess(await api.saveSettings(next))
      await saveTierPreference('lead', leadHarness, leadModel, leadEffort)
      if (tierMode === 'three_tier') await saveTierPreference('middle', middleHarness, middleModel, middleEffort)
      if (tierMode !== 'solo') await saveTierPreference('worker', workerHarness, workerModel, workerEffort)
      const targets = await loadTierTargets()
      setTierTargets(targets)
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
