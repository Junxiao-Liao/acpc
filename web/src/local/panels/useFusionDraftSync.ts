import type { Dispatch, SetStateAction } from 'react'
import { useEffect } from 'react'

import type { DelegationPolicy, Harness, LocalSettings, TierMode, TierTarget } from '../api'

type FusionDraftSyncOptions = {
  harnesses: Harness[]
  settings: LocalSettings
  initialTab: 'tiers' | 'models'
  fallback: string
  tierTargets: TierTarget[]
  loadTierTargets: () => Promise<TierTarget[]>
  setTab: Dispatch<SetStateAction<'tiers' | 'models'>>
  setTierMode: Dispatch<SetStateAction<TierMode>>
  setDelegationPolicy: Dispatch<SetStateAction<DelegationPolicy>>
  setDelegationTimeoutSecs: Dispatch<SetStateAction<string>>
  setIncludeSessionBrief: Dispatch<SetStateAction<boolean>>
  setLeadHarness: Dispatch<SetStateAction<string>>
  setLeadModel: Dispatch<SetStateAction<string>>
  setLeadEffort: Dispatch<SetStateAction<string>>
  setMiddleHarness: Dispatch<SetStateAction<string>>
  setMiddleModel: Dispatch<SetStateAction<string>>
  setMiddleEffort: Dispatch<SetStateAction<string>>
  setWorkerHarness: Dispatch<SetStateAction<string>>
  setWorkerModel: Dispatch<SetStateAction<string>>
  setWorkerEffort: Dispatch<SetStateAction<string>>
  setTierTargets: Dispatch<SetStateAction<TierTarget[]>>
  setHarnessDraftModels: Dispatch<SetStateAction<Record<string, string>>>
}

export function useFusionDraftSync({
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
}: FusionDraftSyncOptions) {
  useEffect(() => {
    setTab(initialTab)
  }, [initialTab, setTab])

  useEffect(() => {
    let cancelled = false
    void loadTierTargets().then((targets) => {
      if (!cancelled) setTierTargets(targets)
    })
    return () => {
      cancelled = true
    }
  }, [loadTierTargets, setTierTargets])

  useEffect(() => {
    const savedEffort = (tier: TierTarget['tier']) =>
      tierTargets.find((target) => target.tier === tier)?.effort ?? ''
    setLeadEffort(savedEffort('lead'))
    setMiddleEffort(savedEffort('middle'))
    setWorkerEffort(savedEffort('worker'))
  }, [tierTargets, setLeadEffort, setMiddleEffort, setWorkerEffort])

  useEffect(() => {
    const valid = (id: string | null) => (id && harnesses.some((h) => h.id === id) ? id : fallback)
    setTierMode(settings.tier_mode)
    setDelegationPolicy(settings.delegation_policy ?? 'flexible')
    setDelegationTimeoutSecs(String(settings.delegation_timeout_secs ?? 600))
    setIncludeSessionBrief(settings.delegation_include_session_brief ?? true)
    setLeadHarness(valid(settings.lead_harness))
    setLeadModel(settings.lead_model ?? '')
    setMiddleHarness((prev) => valid(settings.middle_candidates?.[0]?.harness_id ?? prev))
    setMiddleModel(settings.middle_candidates?.[0]?.model_id ?? '')
    setWorkerHarness((prev) => valid(settings.worker_candidates?.[0]?.harness_id ?? prev))
    setWorkerModel(settings.worker_candidates?.[0]?.model_id ?? '')
  }, [
    settings,
    harnesses,
    fallback,
    setTierMode,
    setDelegationPolicy,
    setDelegationTimeoutSecs,
    setIncludeSessionBrief,
    setLeadHarness,
    setLeadModel,
    setMiddleHarness,
    setMiddleModel,
    setWorkerHarness,
    setWorkerModel,
  ])

  useEffect(() => {
    const drafts: Record<string, string> = {}
    for (const h of harnesses) drafts[h.id] = h.default_model ?? ''
    setHarnessDraftModels(drafts)
  }, [harnesses, setHarnessDraftModels])
}
