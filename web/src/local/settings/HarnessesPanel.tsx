import type { Harness, LocalApi } from '../api'
import { HarnessCard } from '../panels/HarnessCard'
import { HarnessFormModal } from '../panels/HarnessFormModal'
import { RegistrySyncSection } from '../panels/RegistrySyncSection'
import { useHarnessesPanel } from '../panels/useHarnessesPanel'
import { HarnessLoginDialog } from './HarnessLoginDialog'
import { useLocalLogin } from './useLocalLogin'

export function HarnessesPanel({
  api,
  harnesses,
  onChanged,
  report,
}: {
  api: LocalApi | undefined
  harnesses: Harness[]
  onChanged: () => Promise<void>
  report: (message: string) => void
}) {
  const panel = useHarnessesPanel({ harnesses, onChanged })
  const login = useLocalLogin(api, report)

  return (
    <div>
      {harnesses.length > 0 && (
        <ul className="mb-6">
          {harnesses.map((item) => (
            <HarnessCard
              key={item.id}
              item={item}
              busy={panel.busy || login.starting}
              busyAction={panel.busyAction}
              probeConfigured={panel.probeConfigured}
              loadForEdit={panel.loadForEdit}
              removeHarness={panel.removeHarness}
              onSignIn={() => void login.start(item.id)}
            />
          ))}
        </ul>
      )}

      {login.attempt !== null && <HarnessLoginDialog {...login.attempt} onClose={login.close} />}

      <div className="earlier">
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
          <p role="status" className="mt-3 text-text-secondary">
            {panel.status}
          </p>
        )}
      </div>
    </div>
  )
}
