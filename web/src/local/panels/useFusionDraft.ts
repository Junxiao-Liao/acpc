import type { Harness, LocalSettings } from '../api'
import { useFusionDraftState } from './useFusionDraftState'
import { useFusionHarnessActions } from './useFusionHarnessActions'
import { useFusionTierSave } from './useFusionTierSave'

type FusionDraftOptions = {
  harnesses: Harness[]
  settings: LocalSettings
  initialTab: 'tiers' | 'models'
  onSaved: () => Promise<void>
}

export function useFusionDraft({ harnesses, settings, initialTab, onSaved }: FusionDraftOptions) {
  const draft = useFusionDraftState(harnesses, settings, initialTab)
  const { probeHarnessModels, saveHarnessDefaultModel } = useFusionHarnessActions({
    api: draft.api,
    busy: draft.busy,
    harnessDraftModels: draft.harnessDraftModels,
    setBusyAction: draft.setBusyAction,
    setStatus: draft.setStatus,
    onSaved,
  })
  const { save } = useFusionTierSave({
    api: draft.api,
    busy: draft.busy,
    settings,
    tierMode: draft.tierMode,
    delegationPolicy: draft.delegationPolicy,
    delegationTimeoutSecs: draft.delegationTimeoutSecs,
    includeSessionBrief: draft.includeSessionBrief,
    leadHarness: draft.leadHarness,
    leadModel: draft.leadModel,
    leadEffort: draft.leadEffort,
    middleHarness: draft.middleHarness,
    middleModel: draft.middleModel,
    middleEffort: draft.middleEffort,
    workerHarness: draft.workerHarness,
    workerModel: draft.workerModel,
    workerEffort: draft.workerEffort,
    tierTargets: draft.tierTargets,
    loadTierTargets: draft.loadTierTargets,
    setTierTargets: draft.setTierTargets,
    setBusyAction: draft.setBusyAction,
    setStatus: draft.setStatus,
    onSaved,
  })

  return {
    tab: draft.tab,
    setTab: draft.setTab,
    tierMode: draft.tierMode,
    setTierMode: draft.setTierMode,
    delegationPolicy: draft.delegationPolicy,
    setDelegationPolicy: draft.setDelegationPolicy,
    delegationTimeoutSecs: draft.delegationTimeoutSecs,
    setDelegationTimeoutSecs: draft.setDelegationTimeoutSecs,
    includeSessionBrief: draft.includeSessionBrief,
    setIncludeSessionBrief: draft.setIncludeSessionBrief,
    harnessDraftModels: draft.harnessDraftModels,
    setHarnessDraftModels: draft.setHarnessDraftModels,
    status: draft.status,
    busy: draft.busy,
    busyAction: draft.busyAction,
    consumerFlagged: draft.consumerFlagged,
    inheritedPlaceholder: draft.inheritedPlaceholder,
    effortOptionsFor: draft.effortOptionsFor,
    probeHarnessModels,
    saveHarnessDefaultModel,
    save,
    lead: {
      harness: draft.leadHarness,
      model: draft.leadModel,
      effort: draft.leadEffort,
      changeHarness: draft.changeLeadHarness,
      setModel: draft.setLeadModel,
      setEffort: draft.setLeadEffort,
    },
    middle: {
      harness: draft.middleHarness,
      model: draft.middleModel,
      effort: draft.middleEffort,
      changeHarness: draft.changeMiddleHarness,
      setModel: draft.setMiddleModel,
      setEffort: draft.setMiddleEffort,
    },
    worker: {
      harness: draft.workerHarness,
      model: draft.workerModel,
      effort: draft.workerEffort,
      changeHarness: draft.changeWorkerHarness,
      setModel: draft.setWorkerModel,
      setEffort: draft.setWorkerEffort,
    },
  }
}
