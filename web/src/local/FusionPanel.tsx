import { STRINGS } from '../strings'
import type { Harness, LocalSettings } from './api'
import { HarnessDefaultsSection } from './panels/HarnessDefaultsSection'
import { TierRow } from './panels/TierRow'
import { TopologySelector } from './panels/TopologySelector'
import { useFusionDraft } from './panels/useFusionDraft'

type Props = {
  harnesses: Harness[]
  settings: LocalSettings
  initialTab?: 'tiers' | 'models'
  onSaved: () => Promise<void>
  onClose: () => void
  onStartSession?: () => void
}

export function FusionPanel({
  harnesses,
  settings,
  initialTab = 'tiers',
  onSaved,
  onClose,
  onStartSession,
}: Props) {
  const draft = useFusionDraft({ harnesses, settings, initialTab, onSaved })
  const rowProps = {
    harnesses,
    busy: draft.busy,
    busyAction: draft.busyAction,
    inheritedPlaceholder: draft.inheritedPlaceholder,
    effortOptionsFor: draft.effortOptionsFor,
    probeHarnessModels: draft.probeHarnessModels,
  }

  return (
    <section className="create-panel" aria-label={STRINGS.settings.fusion.ariaLabel}>
      <div className="panel-header-row">
        <div className="secret-tools">
          <button
            type="button"
            className={draft.tab === 'tiers' ? undefined : 'quiet-button'}
            onClick={() => draft.setTab('tiers')}
          >
            {STRINGS.settings.fusion.stepTiers}
          </button>
          <button
            type="button"
            className={draft.tab === 'models' ? undefined : 'quiet-button'}
            onClick={() => draft.setTab('models')}
          >
            {STRINGS.settings.fusion.stepModels}
          </button>
        </div>
        <div className="secret-tools">
          {onStartSession && harnesses.length > 0 && (
            <button type="button" disabled={draft.busy} onClick={onStartSession}>
              {STRINGS.works.localWorkspace.startSession}
            </button>
          )}
          <button type="button" className="quiet-button" onClick={onClose}>
            {STRINGS.common.actions.close}
          </button>
        </div>
      </div>

      {harnesses.length === 0 ? (
        <p className="muted-block">{STRINGS.settings.fusion.configureHarnessFirst}</p>
      ) : draft.tab === 'models' ? (
        <HarnessDefaultsSection
          harnesses={harnesses}
          drafts={draft.harnessDraftModels}
          setDrafts={draft.setHarnessDraftModels}
          busy={draft.busy}
          busyAction={draft.busyAction}
          probeHarnessModels={draft.probeHarnessModels}
          saveHarnessDefaultModel={draft.saveHarnessDefaultModel}
        />
      ) : (
        <form className="create-form" onSubmit={(event) => void draft.save(event)}>
          <TopologySelector
            tierMode={draft.tierMode}
            setTierMode={draft.setTierMode}
            delegationPolicy={draft.delegationPolicy}
            setDelegationPolicy={draft.setDelegationPolicy}
            delegationTimeoutSecs={draft.delegationTimeoutSecs}
            setDelegationTimeoutSecs={draft.setDelegationTimeoutSecs}
            includeSessionBrief={draft.includeSessionBrief}
            setIncludeSessionBrief={draft.setIncludeSessionBrief}
          />
          <TierRow
            {...rowProps}
            inputPrefix="fusion-lead"
            harnessLabel={STRINGS.settings.fusion.leadHarness}
            modelLabel={STRINGS.settings.fusion.leadModelOverride}
            effortLabel={STRINGS.settings.fusion.leadEffort}
            harnessId={draft.lead.harness}
            model={draft.lead.model}
            effort={draft.lead.effort}
            onHarnessChange={draft.lead.changeHarness}
            onModelChange={draft.lead.setModel}
            onEffortChange={draft.lead.setEffort}
          />
          {draft.tierMode === 'three_tier' && (
            <TierRow
              {...rowProps}
              inputPrefix="fusion-middle"
              harnessLabel={STRINGS.settings.fusion.middleHarness}
              modelLabel={STRINGS.settings.fusion.middleModelOverride}
              effortLabel={STRINGS.settings.fusion.middleEffort}
              harnessId={draft.middle.harness}
              model={draft.middle.model}
              effort={draft.middle.effort}
              onHarnessChange={draft.middle.changeHarness}
              onModelChange={draft.middle.setModel}
              onEffortChange={draft.middle.setEffort}
            />
          )}
          {draft.tierMode !== 'solo' && (
            <>
              <TierRow
                {...rowProps}
                inputPrefix="fusion-worker"
                harnessLabel={STRINGS.settings.fusion.workerHarness}
                modelLabel={STRINGS.settings.fusion.workerModelOverride}
                effortLabel={STRINGS.settings.fusion.workerEffort}
                harnessId={draft.worker.harness}
                model={draft.worker.model}
                effort={draft.worker.effort}
                onHarnessChange={draft.worker.changeHarness}
                onModelChange={draft.worker.setModel}
                onEffortChange={draft.worker.setEffort}
              />
              {draft.consumerFlagged.length > 0 && (
                <p className="catalog-notice" role="status">
                  {STRINGS.settings.fusion.consumerSubscriptionNote(
                    draft.consumerFlagged.join(', '),
                  )}
                </p>
              )}
            </>
          )}
          <button type="submit" disabled={draft.busy}>
            {draft.busyAction === 'save-tiers'
              ? STRINGS.settings.fusion.saving
              : STRINGS.common.actions.save}
          </button>
        </form>
      )}
      {draft.status !== '' && (
        <p role="status" className="muted-block">
          {draft.status}
        </p>
      )}
    </section>
  )
}
