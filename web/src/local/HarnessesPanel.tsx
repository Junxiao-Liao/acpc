import type { Harness } from './api'
import { HarnessCard } from './panels/HarnessCard'
import { HarnessFormModal } from './panels/HarnessFormModal'
import { RegistrySyncSection } from './panels/RegistrySyncSection'
import { useHarnessesPanel } from './panels/useHarnessesPanel'
import { STRINGS } from '../strings'

type Props = {
  harnesses: Harness[]
  onChanged: () => Promise<void>
  onClose: () => void
  onNextStep?: () => void
  onStartSession?: () => void
}

export function HarnessesPanel({
  harnesses,
  onChanged,
  onClose,
  onNextStep,
  onStartSession,
}: Props) {
  const panel = useHarnessesPanel({ harnesses, onChanged })

  return (
    <section className="create-panel" aria-label={STRINGS.settings.harnesses.ariaLabel}>
      <div className="panel-header-row">
        <strong>{STRINGS.settings.harnesses.step}</strong>
        <div className="secret-tools">
          {onNextStep && harnesses.length > 0 && (
            <button type="button" className="quiet-button" onClick={onNextStep}>
              {STRINGS.settings.harnesses.nextTiersModels}
            </button>
          )}
          {onStartSession && harnesses.length > 0 && (
            <button type="button" disabled={panel.busy} onClick={onStartSession}>
              {STRINGS.works.localWorkspace.startSession}
            </button>
          )}
          <button type="button" className="quiet-button" onClick={onClose}>
            {STRINGS.common.actions.close}
          </button>
        </div>
      </div>

      {harnesses.length > 0 && (
        <ul className="nav-list">
          {harnesses.map((item) => (
            <HarnessCard
              key={item.id}
              item={item}
              busy={panel.busy}
              busyAction={panel.busyAction}
              probeConfigured={panel.probeConfigured}
              loadForEdit={panel.loadForEdit}
              removeHarness={panel.removeHarness}
            />
          ))}
        </ul>
      )}

      <HarnessFormModal
        editingId={panel.editingId}
        derivedId={panel.derivedId}
        commandLine={panel.commandLine}
        setCommandLine={panel.setCommandLine}
        defaultModel={panel.defaultModel}
        setDefaultModel={panel.setDefaultModel}
        formModelOptions={panel.formModelOptions}
        idOverride={panel.idOverride}
        setIdOverride={panel.setIdOverride}
        envText={panel.envText}
        setEnvText={panel.setEnvText}
        loginText={panel.loginText}
        setLoginText={panel.setLoginText}
        consumerSub={panel.consumerSub}
        setConsumerSub={panel.setConsumerSub}
        showAdvanced={panel.showAdvanced}
        setShowAdvanced={panel.setShowAdvanced}
        probeStatus={panel.probeStatus}
        busy={panel.busy}
        busyAction={panel.busyAction}
        probeForm={panel.probeForm}
        saveForm={panel.saveForm}
        resetForm={panel.resetForm}
      />

      <RegistrySyncSection
        catalog={panel.catalog}
        filter={panel.filter}
        setFilter={panel.setFilter}
        pendingConsent={panel.pendingConsent}
        setPendingConsent={panel.setPendingConsent}
        registryItems={panel.registryItems}
        busy={panel.busy}
        busyAction={panel.busyAction}
        syncOfficialRegistry={panel.syncOfficialRegistry}
        saveResolvedAgent={panel.saveResolvedAgent}
        handleRegistryPick={panel.handleRegistryPick}
      />

      {panel.status !== '' && (
        <p role="status" className="muted-block">
          {panel.status}
        </p>
      )}
    </section>
  )
}
