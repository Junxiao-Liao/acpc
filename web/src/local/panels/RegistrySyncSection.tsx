import { STRINGS } from '../../strings'
import type { RegistryAgentCandidate, RegistryCatalogSnapshot } from '../api'
import { formatCommandLine } from './harnessFormHelpers'
import type { PendingConsent } from './useHarnessesPanel'

type RegistrySyncSectionProps = {
  catalog: RegistryCatalogSnapshot
  filter: string
  setFilter: (value: string) => void
  pendingConsent: PendingConsent | null
  setPendingConsent: (value: PendingConsent | null) => void
  registryItems: RegistryAgentCandidate[]
  busy: boolean
  busyAction: string | null
  syncOfficialRegistry: () => Promise<void>
  saveResolvedAgent: (agentId: string, command: string, args: string[]) => Promise<void>
  handleRegistryPick: (agent: RegistryAgentCandidate) => void
}

export function RegistrySyncSection({
  catalog,
  filter,
  setFilter,
  pendingConsent,
  setPendingConsent,
  registryItems,
  busy,
  busyAction,
  syncOfficialRegistry,
  saveResolvedAgent,
  handleRegistryPick,
}: RegistrySyncSectionProps) {
  return (
    <div className="nav-group">
      <div className="panel-header-row">
        <span className="muted-block">
          {catalog.synced_at_ms !== null
            ? STRINGS.settings.harnesses.registrySummarySynced(catalog.agents.length)
            : STRINGS.settings.harnesses.registrySummaryUnsynced}
        </span>
        <button
          type="button"
          className="quiet-button"
          disabled={busy}
          onClick={() => void syncOfficialRegistry()}
        >
          {busyAction === 'sync'
            ? STRINGS.settings.harnesses.syncing
            : catalog.synced_at_ms !== null
              ? STRINGS.settings.harnesses.refreshRegistry
              : STRINGS.settings.harnesses.syncRegistry}
        </button>
      </div>
      {catalog.agents.length > 0 && (
        <input
          aria-label={STRINGS.settings.harnesses.filterRegistry}
          value={filter}
          placeholder={STRINGS.settings.harnesses.searchSyncedAgentsPlaceholder(
            catalog.agents.length,
          )}
          onChange={(event) => setFilter(event.currentTarget.value)}
        />
      )}
      {pendingConsent !== null && (
        <div className="nav-group" role="alert">
          <p className="muted-block">
            <strong>{STRINGS.settings.harnesses.runnerConsentTitle(pendingConsent.runner)}</strong>{' '}
            {STRINGS.settings.harnesses.runnerConsentBody(pendingConsent.id, pendingConsent.name)}
            <code>{formatCommandLine(pendingConsent.command, pendingConsent.args)}</code>.
            {!pendingConsent.runnerAvailable &&
              STRINGS.settings.harnesses.runnerPathWarning(pendingConsent.runner)}
          </p>
          <div className="secret-tools">
            <button
              type="button"
              disabled={busy}
              onClick={() =>
                void saveResolvedAgent(
                  pendingConsent.id,
                  pendingConsent.command,
                  pendingConsent.args,
                )
              }
            >
              {STRINGS.settings.harnesses.confirmAndAdd}
            </button>
            <button
              type="button"
              className="quiet-button"
              disabled={busy}
              onClick={() => setPendingConsent(null)}
            >
              {STRINGS.common.actions.cancel}
            </button>
          </div>
        </div>
      )}
      {registryItems.length > 0 && (
        <ul className="registry-list" aria-label={STRINGS.settings.harnesses.registryAgents}>
          {registryItems.map((agent) => {
            const badge =
              agent.resolution.kind === 'local_binary'
                ? STRINGS.settings.harnesses.pathBadge
                : agent.resolution.kind === 'package_runner'
                  ? STRINGS.settings.harnesses.runnerBadge(agent.resolution.runner)
                  : STRINGS.settings.harnesses.manualBadge
            return (
              <li key={agent.id} className="registry-card">
                <div>
                  <strong>{agent.name}</strong> <code className="muted-inline">{agent.id}</code>{' '}
                  <span className="badge-inline">{badge}</span>
                  {agent.version && (
                    <span className="muted-inline">
                      {STRINGS.settings.harnesses.versionSuffix(agent.version)}
                    </span>
                  )}
                  {agent.description && <p className="muted-block">{agent.description}</p>}
                </div>
                <button
                  type="button"
                  className="quiet-button"
                  disabled={busy}
                  onClick={() => handleRegistryPick(agent)}
                >
                  {agent.resolution.kind === 'unavailable'
                    ? STRINGS.settings.harnesses.prefill
                    : STRINGS.settings.harnesses.add}
                </button>
              </li>
            )
          })}
        </ul>
      )}
    </div>
  )
}
