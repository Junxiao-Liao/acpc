import { useCallback, useEffect, useState } from 'react'
import type { FormEvent } from 'react'

import type {
  DelegationPolicy,
  Harness,
  LocalSettings,
  TierMode,
  TierPreferencesInput,
  TierTarget,
} from '../api'
import { errorMessage, requireData, requireSuccess } from '../api'
import { STRINGS } from '../../strings'

type FusionDraftOptions = {
  harnesses: Harness[]
  settings: LocalSettings
  initialTab: 'tiers' | 'models'
  onSaved: () => Promise<void>
}

function emptyToNull(value: string): string | null {
  const trimmed = value.trim()
  return trimmed === '' ? null : trimmed
}

export function useFusionDraft({ harnesses, settings, initialTab, onSaved }: FusionDraftOptions) {
  const api = window.acpcLocal
  const fallback = harnesses[0]?.id ?? ''
  const [tab, setTab] = useState<'tiers' | 'models'>(initialTab)
  const [tierMode, setTierMode] = useState<TierMode>(settings.tier_mode)
  const [delegationPolicy, setDelegationPolicy] = useState<DelegationPolicy>(settings.delegation_policy ?? 'flexible')
  const [delegationTimeoutSecs, setDelegationTimeoutSecs] = useState(String(settings.delegation_timeout_secs ?? 600))
  const [includeSessionBrief, setIncludeSessionBrief] = useState(settings.delegation_include_session_brief ?? true)
  const [leadHarness, setLeadHarness] = useState(settings.lead_harness ?? fallback)
  const [leadModel, setLeadModel] = useState(settings.lead_model ?? '')
  const [leadEffort, setLeadEffort] = useState('')
  const [middleHarness, setMiddleHarness] = useState(settings.middle_harness ?? fallback)
  const [middleModel, setMiddleModel] = useState(settings.middle_model ?? '')
  const [middleEffort, setMiddleEffort] = useState('')
  const [workerHarness, setWorkerHarness] = useState(settings.worker_harness ?? fallback)
  const [workerModel, setWorkerModel] = useState(settings.worker_model ?? '')
  const [workerEffort, setWorkerEffort] = useState('')
  const [tierTargets, setTierTargets] = useState<TierTarget[]>([])
  const [harnessDraftModels, setHarnessDraftModels] = useState<Record<string, string>>({})
  const [status, setStatus] = useState('')
  const [busyAction, setBusyAction] = useState<string | null>(null)
  const busy = busyAction !== null

  const loadTierTargets = useCallback(async (): Promise<TierTarget[]> => {
    if (api === undefined) return []
    try {
      return requireData(requireSuccess(await api.tierTargets())).targets
    } catch {
      return []
    }
  }, [api])

  useEffect(() => {
    setTab(initialTab)
  }, [initialTab])

  useEffect(() => {
    let cancelled = false
    void loadTierTargets().then((targets) => {
      if (!cancelled) setTierTargets(targets)
    })
    return () => {
      cancelled = true
    }
  }, [loadTierTargets])

  useEffect(() => {
    const savedEffort = (tier: TierTarget['tier']) =>
      tierTargets.find((target) => target.tier === tier)?.effort ?? ''
    setLeadEffort(savedEffort('lead'))
    setMiddleEffort(savedEffort('middle'))
    setWorkerEffort(savedEffort('worker'))
  }, [tierTargets])

  useEffect(() => {
    const valid = (id: string | null) =>
      id && harnesses.some((h) => h.id === id) ? id : fallback
    setTierMode(settings.tier_mode)
    setDelegationPolicy(settings.delegation_policy ?? 'flexible')
    setDelegationTimeoutSecs(String(settings.delegation_timeout_secs ?? 600))
    setIncludeSessionBrief(settings.delegation_include_session_brief ?? true)
    setLeadHarness(valid(settings.lead_harness))
    setLeadModel(settings.lead_model ?? '')
    setMiddleHarness((prev) => valid(settings.middle_harness ?? prev))
    setMiddleModel(settings.middle_model ?? '')
    setWorkerHarness((prev) => valid(settings.worker_harness ?? prev))
    setWorkerModel(settings.worker_model ?? '')
  }, [settings, harnesses, fallback])

  useEffect(() => {
    const drafts: Record<string, string> = {}
    for (const h of harnesses) drafts[h.id] = h.default_model ?? ''
    setHarnessDraftModels(drafts)
  }, [harnesses])

  const harnessById = (id: string) => harnesses.find((h) => h.id === id)
  const inheritedPlaceholder = (id: string) => {
    const defaultModel = harnessById(id)?.default_model
    return defaultModel ? STRINGS.settings.fusion.inherits(defaultModel) : STRINGS.settings.fusion.agentDefault
  }
  const effortOptionsFor = (harnessId: string, modelId: string) => {
    const harness = harnessById(harnessId)
    const explicit = modelId.trim()
    const effectiveModel = explicit !== '' ? explicit : (harness?.default_model ?? '')
    const modelOptions = effectiveModel !== '' ? harness?.model_effort_options?.[effectiveModel] : undefined
    return modelOptions !== undefined && modelOptions.length > 0 ? modelOptions : (harness?.effort_options ?? [])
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
        ((tierMode === 'three_tier' && h.id === middleHarness) || (tierMode !== 'solo' && h.id === workerHarness)),
    )
    .map((h) => h.id)

  const probeHarnessModels = async (item: Harness) => {
    if (api === undefined || busy) return
    setBusyAction(`probe:${item.id}`)
    setStatus(STRINGS.settings.fusion.probingModels(item.id))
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
        await onSaved()
        setStatus(STRINGS.settings.fusion.discoveredModels(reply.models?.length ?? 0, item.id))
      } else {
        setStatus(STRINGS.settings.fusion.probeFailedWithError(item.id, reply.error))
      }
    } catch (error) {
      setStatus(errorMessage(error, STRINGS.settings.fusion.probeFailed(item.id)))
    } finally {
      setBusyAction(null)
    }
  }

  const saveHarnessDefaultModel = async (item: Harness) => {
    if (api === undefined || busy) return
    const nextModel = emptyToNull(harnessDraftModels[item.id] ?? '')
    setBusyAction(`model:${item.id}`)
    try {
      requireSuccess(
        await api.saveHarness(item.id, {
          command: item.command,
          args: item.args,
          env: item.env,
          login: item.login,
          consumer_subscription: item.consumer_subscription,
          default_model: nextModel,
        }),
      )
      await onSaved()
      setStatus(STRINGS.settings.fusion.defaultModelSaved(item.id, nextModel ?? STRINGS.settings.fusion.agentDefault))
    } catch (error) {
      setStatus(errorMessage(error, STRINGS.settings.fusion.updateModelFailed(item.id)))
    } finally {
      setBusyAction(null)
    }
  }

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

  return {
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
    harnessDraftModels,
    setHarnessDraftModels,
    status,
    busy,
    busyAction,
    consumerFlagged,
    inheritedPlaceholder,
    effortOptionsFor,
    probeHarnessModels,
    saveHarnessDefaultModel,
    save,
    lead: { harness: leadHarness, model: leadModel, effort: leadEffort, changeHarness: changeLeadHarness, setModel: setLeadModel, setEffort: setLeadEffort },
    middle: { harness: middleHarness, model: middleModel, effort: middleEffort, changeHarness: changeMiddleHarness, setModel: setMiddleModel, setEffort: setMiddleEffort },
    worker: { harness: workerHarness, model: workerModel, effort: workerEffort, changeHarness: changeWorkerHarness, setModel: setWorkerModel, setEffort: setWorkerEffort },
  }
}
